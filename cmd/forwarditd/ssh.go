package main

import (
	"crypto/ed25519"
	"crypto/rand"
	"encoding/pem"
	"errors"
	"flag"
	"fmt"
	"io"
	"net"
	"os"
	"path/filepath"
	"strings"
	"time"

	"golang.org/x/crypto/ssh"
	sshagent "golang.org/x/crypto/ssh/agent"
	"golang.org/x/crypto/ssh/knownhosts"
)

func sshMain(args []string) int {
	err := runSSH(args, os.Stdin, os.Stdout, os.Stderr)
	if err == nil {
		return 0
	}
	var exit *ssh.ExitError
	if errors.As(err, &exit) && exit.ExitStatus() > 0 {
		return exit.ExitStatus()
	}
	fmt.Fprintln(os.Stderr, err)
	return 255
}

func readIdentity(path string) ([]byte, error) {
	f, e := os.Open(path)
	if e != nil {
		return nil, e
	}
	defer f.Close()
	info, e := f.Stat()
	if e != nil {
		return nil, e
	}
	if !info.Mode().IsRegular() || info.Size() > 65536 {
		return nil, errors.New("expected a private key file up to 64 KiB")
	}
	return io.ReadAll(io.LimitReader(f, 65536))
}

func parseIdentity(data []byte) (ssh.Signer, error) {
	signer, err := ssh.ParsePrivateKey(data)
	if err != nil {
		return nil, errors.New("expected an unencrypted SSH private key; use an agent for encrypted keys")
	}
	return signer, nil
}

func manageKey(action, path, source string, out io.Writer) error {
	var data []byte
	var err error
	switch action {
	case "generate":
		_, key, e := ed25519.GenerateKey(rand.Reader)
		if e != nil {
			return e
		}
		block, e := ssh.MarshalPrivateKey(key, "Forward It")
		if e != nil {
			return e
		}
		data = pem.EncodeToMemory(block)
	case "import":
		data, err = readIdentity(source)
	case "public":
		data, err = readIdentity(path)
	}
	if err != nil {
		return err
	}
	signer, err := parseIdentity(data)
	if err != nil {
		return err
	}
	if action != "public" {
		// Publish a complete file without replacing an existing identity.
		tmp, e := os.CreateTemp(filepath.Dir(path), ".key-*")
		if e != nil {
			return e
		}
		defer os.Remove(tmp.Name())
		_, err = tmp.Write(data)
		closeErr := tmp.Close()
		if err != nil {
			return err
		}
		if closeErr != nil {
			return closeErr
		}
		if err = os.Link(tmp.Name(), path); err != nil {
			return err
		}
	}
	_, err = out.Write(ssh.MarshalAuthorizedKey(signer.PublicKey()))
	return err
}

// Check each trust source independently so an app pin cannot mask a changed key.
func hostCheck(paths []string) (ssh.HostKeyCallback, error) {
	var checks []ssh.HostKeyCallback
	for _, p := range paths {
		if _, e := os.Lstat(p); os.IsNotExist(e) {
			continue
		} else if e != nil {
			return nil, e
		}
		cb, e := knownhosts.New(p)
		if e != nil {
			return nil, e
		}
		checks = append(checks, cb)
	}
	return func(addr string, remote net.Addr, key ssh.PublicKey) error {
		matched := false
		for _, cb := range checks {
			err := cb(addr, remote, key)
			if err == nil {
				matched = true
				continue
			}
			var miss *knownhosts.KeyError
			if !errors.As(err, &miss) || len(miss.Want) > 0 {
				return fmt.Errorf("SSH host key changed or invalid in known_hosts: %w", err)
			}
		}
		if !matched {
			return &unknownHost{ssh.FingerprintSHA256(key)}
		}
		return nil
	}, nil
}

type unknownHost struct{ fingerprint string }

func (e *unknownHost) Error() string {
	return "Unknown SSH host key " + e.fingerprint + ". Verify a new host key before connecting."
}

func runSSH(args []string, in io.Reader, out, stderr io.Writer) error {
	if len(args) == 0 {
		return errors.New("expected ssh generate/import/public/probe/trust/exec")
	}
	action := args[0]
	f := flag.NewFlagSet("ssh", flag.ContinueOnError)
	dir := f.String("dir", "", "Forward It state directory")
	host := f.String("host", "", "hostname")
	port := f.Int("port", 22, "port")
	user := f.String("user", "", "login")
	auth := f.String("auth", "app", "app, file or agent")
	identity := f.String("identity", "", "private key path")
	command := f.String("command", "sh -s", "remote command (stdin forwarded)")
	approved := f.String("fingerprint", "", "verified SHA256 fingerprint")
	if err := f.Parse(args[1:]); err != nil {
		return err
	}
	if *dir == "" || f.NArg() != 0 {
		return errors.New("specify -dir and named options only")
	}
	if err := os.MkdirAll(*dir, 0700); err != nil {
		return err
	}
	keyPath := filepath.Join(*dir, "ssh-key")
	switch action {
	case "generate", "import", "public":
		return manageKey(action, keyPath, *identity, out)
	case "probe", "trust", "exec":
	default:
		return errors.New("invalid SSH action")
	}
	if *port < 1 || *port > 65535 || *host == "" || strings.Trim(*host, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-._:") != "" || *user == "" {
		return errors.New("invalid SSH destination")
	}
	addr := net.JoinHostPort(strings.ToLower(*host), fmt.Sprint(*port))
	home, err := os.UserHomeDir()
	if err != nil {
		return err
	}
	pins := filepath.Join(*dir, "ssh-known-hosts")
	paths := []string{filepath.Join(home, ".ssh", "known_hosts"), filepath.Join(home, ".ssh", "known_hosts2"), pins}
	if filepath.Separator == '\\' {
		if base := os.Getenv("ProgramData"); base != "" {
			paths = append(paths, filepath.Join(base, "ssh", "ssh_known_hosts"))
		}
	} else {
		paths = append(paths, "/etc/ssh/ssh_known_hosts", "/etc/ssh/ssh_known_hosts2")
	}
	check, err := hostCheck(paths)
	if err != nil {
		return err
	}
	cfg := &ssh.ClientConfig{User: *user, HostKeyCallback: check, Timeout: 30 * time.Second}
	var candidate ssh.PublicKey
	var peer net.Addr
	if action != "exec" {
		cfg.HostKeyCallback = func(address string, remote net.Addr, key ssh.PublicKey) error {
			e := check(address, remote, key)
			if e == nil {
				return errors.New("SSH host key already trusted")
			}
			var unknown *unknownHost
			if errors.As(e, &unknown) {
				candidate = key
				peer = remote
			}
			return e
		}
	} else {
		switch *auth {
		case "agent":
			sock, err := net.DialTimeout("unix", os.Getenv("SSH_AUTH_SOCK"), 10*time.Second)
			if err != nil {
				return err
			}
			defer sock.Close()
			cfg.Auth = []ssh.AuthMethod{ssh.PublicKeysCallback(sshagent.NewClient(sock).Signers)}
		case "file", "app":
			if *auth == "file" {
				keyPath = *identity
			}
			data, err := readIdentity(keyPath)
			if err != nil {
				return err
			}
			signer, err := parseIdentity(data)
			if err != nil {
				return err
			}
			cfg.Auth = []ssh.AuthMethod{ssh.PublicKeys(signer)}
		default:
			return errors.New("invalid SSH authentication")
		}
	}
	client, err := ssh.Dial("tcp", addr, cfg)
	if candidate != nil {
		fp := ssh.FingerprintSHA256(candidate)
		if action == "probe" {
			_, err = fmt.Fprintln(out, fp)
			return err
		}
		if *approved != fp {
			return errors.New("host fingerprint does not match approval")
		}
		// Another process may have approved a different key during the handshake.
		return withStateLock(*dir, func() error {
			fresh, e := hostCheck(paths)
			if e != nil {
				return e
			}
			var unknown *unknownHost
			if e = fresh(addr, peer, candidate); !errors.As(e, &unknown) {
				return e
			}
			file, e := os.OpenFile(pins, os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0600)
			if e != nil {
				return e
			}
			_, e = fmt.Fprintln(file, "\n"+knownhosts.Line([]string{addr}, candidate))
			return errors.Join(e, file.Close())
		})
	}
	if err != nil {
		return err
	}
	defer client.Close()
	if action != "exec" {
		return errors.New("missing host key")
	}
	session, err := client.NewSession()
	if err != nil {
		return err
	}
	defer session.Close()
	session.Stdin = in
	session.Stdout = out
	session.Stderr = stderr
	return session.Run(*command)
}
