package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"net/netip"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"
)

const defaultUIPort = 7440

func main() {
	ctx, cancel := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer cancel()
	if err := run(ctx, os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "forward-it:", err)
		os.Exit(1)
	}
}

func run(ctx context.Context, args []string) error {
	if len(args) < 2 {
		return errors.New("expected relay init/run or agent init/run/password")
	}
	flags := flag.NewFlagSet(args[0]+" "+args[1], flag.ContinueOnError)
	dir := flags.String("dir", "", "state directory (default ./"+args[0]+"-data)")
	var action func(string) error

	switch args[0] + " " + args[1] {
	case "relay init":
		host := flags.String("host", "", "public dual-stack DNS name or public IP")
		bind := flags.String("bind", "::", "VPS bind address")
		port := flags.Int("tunnel-port", 7000, "agent tunnel TCP port")
		ports := flags.String("ports", "20000-20100", "allowed public forwarding ports")
		action = func(dir string) error {
			return initRelay(dir, *host, *bind, *port, *ports)
		}
	case "relay run":
		action = func(dir string) error {
			_, err := os.Stat(filepath.Join(dir, relayFile))
			if err != nil {
				return err
			}
			return withStateLock(dir, func() error {
				done, err := startEngine(ctx, "frps", dir, relayFile)
				if err != nil {
					return err
				}
				return <-done
			})
		}
	case "agent init":
		pairFile := flags.String("pairing", "", "private relay pairing file")
		port := flags.Int("ui-port", defaultUIPort, "local UI port")
		action = func(dir string) error { return initAgent(dir, *pairFile, *port) }
	case "agent run":
		action = func(dir string) error {
			return withStateLock(dir, func() error { return runAgent(ctx, dir) })
		}
	case "agent password":
		action = func(dir string) error {
			var settings agentSettings
			if err := readJSON(filepath.Join(dir, agentFile), &settings); err != nil {
				return err
			}
			fmt.Println(settings.Password)
			return nil
		}
	default:
		return errors.New("expected relay init/run or agent init/run/password")
	}
	if err := flags.Parse(args[2:]); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return nil
		}
		return err
	}
	if flags.NArg() != 0 {
		return fmt.Errorf("unexpected argument %q", flags.Arg(0))
	}
	if *dir == "" {
		*dir = args[0] + "-data"
	}
	absolute, err := filepath.Abs(*dir)
	if err != nil {
		return err
	}
	return action(absolute)
}

func initRelay(dir, host, bind string, port int, ports string) error {
	ip, err := netip.ParseAddr(bind)
	if err != nil || ip.IsMulticast() {
		return errors.New("bind address must be a local IP address")
	}
	allowed, err := parsePortRange(ports)
	if err != nil {
		return err
	}
	p := pairing{Host: host, TunnelPort: port, Ports: allowed}
	if err := p.validateEndpoint(); err != nil {
		return err
	}
	cert, key, err := newCertificate(p.Host)
	if err != nil {
		return err
	}
	p.Certificate = string(cert)
	p.Token, err = randomCredential()
	if err != nil {
		return err
	}
	if err := p.validate(); err != nil {
		return err
	}

	cfg := map[string]any{
		"bindAddr":      bind,
		"proxyBindAddr": bind,
		"bindPort":      p.TunnelPort,
		"allowPorts":    []portRange{p.Ports},
		"auth":          p.auth(),
		"transport": map[string]any{
			"tls": map[string]any{"force": true, "certFile": certFile, "keyFile": keyFile},
		},
	}

	err = initDirectory(dir, func() error {
		if err := writePrivate(filepath.Join(dir, certFile), cert); err != nil {
			return err
		}
		if err := writePrivate(filepath.Join(dir, keyFile), key); err != nil {
			return err
		}
		if err := writeJSON(filepath.Join(dir, relayFile), cfg); err != nil {
			return err
		}
		return writeJSON(filepath.Join(dir, pairingFile), p)
	})
	if err == nil {
		fmt.Printf("Relay ready at %s\nPrivate pairing file: %s\n", p.endpoint(p.TunnelPort), filepath.Join(dir, pairingFile))
	}
	return err
}

func initAgent(dir, file string, port int) error {
	if file == "" {
		return errors.New("agent init requires -pairing")
	}
	var settings agentSettings
	if err := readJSON(file, &settings.Relay); err != nil {
		return err
	}
	password, err := randomCredential()
	if err != nil {
		return err
	}
	settings.UIPort = port
	settings.Password = password
	if err := settings.validate(); err != nil {
		return err
	}
	err = initDirectory(dir, func() error {
		if err := writePrivate(filepath.Join(dir, certFile), []byte(settings.Relay.Certificate)); err != nil {
			return err
		}
		if err := writeJSON(filepath.Join(dir, agentFile), settings); err != nil {
			return err
		}
		return writeJSON(filepath.Join(dir, forwardsFile), forwardConfig{Proxies: []forward{}})
	})
	if err == nil {
		fmt.Printf("Agent paired with %s\nLocal UI: http://127.0.0.1:%d\n", settings.Relay.endpoint(settings.Relay.TunnelPort), port)
	}
	return err
}

func withStateLock(dir string, action func() error) error {
	file, err := os.OpenFile(filepath.Join(dir, ".lock"), os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		return err
	}
	defer file.Close()
	if err := syscall.Flock(int(file.Fd()), syscall.LOCK_EX|syscall.LOCK_NB); err != nil {
		return fmt.Errorf("lock %s: %w", dir, err)
	}
	return action()
}

func startEngine(ctx context.Context, name, dir, config string) (<-chan error, error) {
	path, err := os.Executable()
	if err != nil {
		return nil, err
	}
	cmd := exec.CommandContext(ctx, filepath.Join(filepath.Dir(path), name), "-c", config)
	cmd.Dir = dir
	cmd.Stdout, cmd.Stderr = os.Stderr, os.Stderr
	cmd.SysProcAttr = &syscall.SysProcAttr{Pdeathsig: syscall.SIGTERM}
	cmd.Cancel = func() error { return cmd.Process.Signal(syscall.SIGTERM) }
	cmd.WaitDelay = 4 * time.Second
	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("start %s: %w", name, err)
	}
	done := make(chan error, 1)
	go func() {
		err := cmd.Wait()
		if ctx.Err() != nil {
			done <- nil
		} else if err == nil {
			done <- fmt.Errorf("%s exited unexpectedly", name)
		} else {
			done <- fmt.Errorf("%s: %w", name, err)
		}
	}()
	return done, nil
}

func drainAndClose(r io.ReadCloser) {
	_, _ = io.Copy(io.Discard, io.LimitReader(r, 1<<20))
	_ = r.Close()
}
