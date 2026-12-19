package main

import (
	"bytes"
	"crypto/ed25519"
	"crypto/rand"
	"errors"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"golang.org/x/crypto/ssh"
	sshagent "golang.org/x/crypto/ssh/agent"
	"golang.org/x/crypto/ssh/knownhosts"
)

func testSSHServer(t *testing.T, allowed ssh.PublicKey, stage string) (string, ssh.PublicKey) {
	t.Helper()
	_, key, _ := ed25519.GenerateKey(rand.Reader)
	signer, _ := ssh.NewSignerFromKey(key)
	cfg := &ssh.ServerConfig{PublicKeyCallback: func(c ssh.ConnMetadata, k ssh.PublicKey) (*ssh.Permissions, error) {
		if c.User() != "deploy" || !bytes.Equal(allowed.Marshal(), k.Marshal()) {
			return nil, errors.New("wrong identity")
		}
		return nil, nil
	}}
	cfg.AddHostKey(signer)
	l, e := net.Listen("tcp", "127.0.0.1:0")
	if e != nil {
		t.Fatal(e)
	}
	t.Cleanup(func() { l.Close() })
	go func() {
		for {
			c, e := l.Accept()
			if e != nil {
				return
			}
			go func() {
				defer c.Close()
				c.SetDeadline(time.Now().Add(10 * time.Second))
				_, channels, requests, e := ssh.NewServerConn(c, cfg)
				if e != nil {
					return
				}
				go ssh.DiscardRequests(requests)
				for channel := range channels {
					ch, reqs, e := channel.Accept()
					if e != nil {
						return
					}
					defer ch.Close()
					req := <-reqs
					if req == nil || req.Type != "exec" {
						return
					}
					req.Reply(true, nil)

					var request struct{ Command string }
					if ssh.Unmarshal(req.Payload, &request) != nil {
						return
					}
					if request.Command == "stage-fixture" {
						// Only run the repository fixture, never a client-provided command.
						cmd := exec.Command("sh", "-c", stage)
						cmd.Stdin = ch
						cmd.Stdout = ch
						cmd.Stderr = ch.Stderr()
						if cmd.Run() != nil {
							return
						}
						ch.SendRequest("exit-status", false, ssh.Marshal(struct{ Code uint32 }{0}))
						return
					}
					io.Copy(ch, ch)
					fmt.Fprint(ch.Stderr(), "diagnostic")
					ch.SendRequest("exit-status", false, ssh.Marshal(struct{ Code uint32 }{17}))
					return
				}
			}()
		}
	}()
	_, port, _ := net.SplitHostPort(l.Addr().String())
	return port, signer.PublicKey()
}

func TestBuiltinSSH(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("HOME", dir)
	t.Setenv("USERPROFILE", dir)
	t.Setenv("ProgramData", dir)
	var out, stderr bytes.Buffer
	call := func(action string, opts ...string) error {
		out.Reset()
		stderr.Reset()
		return runSSH(append([]string{action, "-dir", dir}, opts...), strings.NewReader("bundle\x00data"), &out, &stderr)
	}
	must := func(e error) {
		t.Helper()
		if e != nil {
			t.Fatal(e)
		}
	}
	bad := filepath.Join(dir, "bad")
	must(os.WriteFile(bad, []byte("invalid"), 0600))
	if call("import", "-identity", bad) == nil {
		t.Fatal("invalid import")
	}
	must(call("generate"))
	pub, _, _, _, e := ssh.ParseAuthorizedKey(out.Bytes())
	must(e)
	if call("generate") == nil {
		t.Fatal("overwrote key")
	}
	path := filepath.Join(dir, "ssh-key")
	info, e := os.Stat(path)
	must(e)
	if runtime.GOOS != "windows" && info.Mode().Perm() != 0600 {
		t.Fatal(info.Mode())
	}
	must(call("import", "-dir", filepath.Join(dir, "copy"), "-identity", path))
	if !bytes.Equal(out.Bytes(), ssh.MarshalAuthorizedKey(pub)) {
		t.Fatal("import changed key")
	}

	// Exercise the actual upload prefix in a sandbox directory. Simulate
	// root ownership while checking the real modes of both created paths.
	script, e := os.ReadFile("../../desktop/src/ssh-install.sh")
	must(e)
	prefix, _, ok := strings.Cut(string(script), "printf '%s  %s")
	if !ok {
		t.Fatal("missing digest check")
	}
	stage := "mktemp() { command mktemp -d; }\nstat() { echo 0:0:$(command stat -c %a \"$3\"); }\n" + prefix + `command stat -c %a "$work" "$work/bundle.tar"
cat "$work/bundle.tar"`
	port, server := testSSHServer(t, pub, stage)
	dest := []string{"-host", "127.0.0.1", "-port", port, "-user", "deploy"}
	fp := ssh.FingerprintSHA256(server)
	if e := call("exec", dest...); e == nil || !strings.Contains(e.Error(), fp) {
		t.Fatal(e)
	}
	must(call("probe", dest...))
	if strings.TrimSpace(out.String()) != fp {
		t.Fatal(out.String())
	}
	if call("trust", append(dest, "-fingerprint", "bad")...) == nil {
		t.Fatal("accepted wrong approval")
	}
	must(call("trust", append(dest, "-fingerprint", fp)...))
	execute := func(auth ...string) {
		t.Helper()
		var exit *ssh.ExitError
		e := call("exec", append(dest, auth...)...)
		if !errors.As(e, &exit) || exit.ExitStatus() != 17 || out.String() != "bundle\x00data" || stderr.String() != "diagnostic" {
			t.Fatalf("%v %q %q", e, out.String(), stderr.String())
		}
	}
	execute()
	if runtime.GOOS == "linux" {
		must(call("exec", append(dest, "-command", "stage-fixture")...))
		if out.String() != "700\n600\nbundle\x00data" {
			t.Fatalf("unsafe upload: %q", out.String())
		}
	}
	execute("-auth", "file", "-identity", path)
	t.Run("agent", func(t *testing.T) {
		sock := filepath.Join(t.TempDir(), "agent")
		l, e := net.Listen("unix", sock)
		if e != nil {
			t.Skip(e)
		}
		defer l.Close()
		t.Setenv("SSH_AUTH_SOCK", sock)
		raw, e := os.ReadFile(path)
		must(e)
		key, e := ssh.ParseRawPrivateKey(raw)
		must(e)
		ring := sshagent.NewKeyring()
		must(ring.Add(sshagent.AddedKey{PrivateKey: key}))
		go func() {
			c, e := l.Accept()
			if e == nil {
				defer c.Close()
				sshagent.ServeAgent(ring, c)
			}
		}()
		execute("-auth", "agent")
	})
	must(os.Mkdir(filepath.Join(dir, ".ssh"), 0700))
	known := filepath.Join(dir, ".ssh", "known_hosts")
	line := func(k ssh.PublicKey) []byte { return []byte(knownhosts.Line([]string{"127.0.0.1:" + port}, k) + "\n") }
	must(os.WriteFile(known, line(pub), 0600))
	for _, action := range []string{"exec", "probe", "trust"} {
		if e := call(action, append(dest, "-fingerprint", fp)...); e == nil || !strings.Contains(e.Error(), "changed") {
			t.Fatalf("%s: %v", action, e)
		}
	}
	must(os.WriteFile(known, line(server), 0600))
	must(os.Remove(filepath.Join(dir, "ssh-known-hosts")))
	execute()
}
