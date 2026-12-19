package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"
)

func main() {
	if len(os.Args) > 1 && os.Args[1] == "ssh" {
		os.Exit(sshMain(os.Args[2:]))
	}
	if handled, err := platformService(os.Args[1:]); handled {
		if err != nil {
			log.Print(err)
			os.Exit(1)
		}
		return
	}
	ctx, cancel := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer cancel()
	if err := run(ctx, os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "forward-it:", err)
		os.Exit(1)
	}
}

func run(ctx context.Context, args []string) error {
	if len(args) >= 1 && args[0] == "version" {
		fmt.Println(appVersion)
		return nil
	}
	if len(args) >= 1 && args[0] == "update" {
		return runUpdateCommand(ctx, args)
	}
	if len(args) < 2 {
		return errors.New("expected relay init/run, agent init/run, update check/apply, or version")
	}
	flags := flag.NewFlagSet(args[0]+" "+args[1], flag.ContinueOnError)
	dir := flags.String("dir", "", "state directory (default ./"+args[0]+"-data)")
	var action func(string) error

	switch args[0] + " " + args[1] {
	case "relay init":
		host := flags.String("host", "", "public dual-stack DNS name or public IP")
		bind := flags.String("bind", "::", "dual-stack bind address, must be ::")
		port := flags.Int("tunnel-port", 7000, "agent tunnel TCP port")
		ports := flags.String("ports", "20000-20100", "allowed public forwarding ports")
		action = func(dir string) error {
			return initRelay(dir, *host, *bind, *port, *ports)
		}
	case "relay run":
		action = func(dir string) error {
			if err := checkRelay(dir); err != nil {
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
	case "relay check":
		action = checkRelay
	case "agent init":
		pairFile := flags.String("pairing", "", "private relay pairing file")
		action = func(dir string) error { return initAgent(dir, *pairFile) }
	case "desktop request":
		method := flags.String("method", "", "desktop request")
		action = func(dir string) error { return desktopRequest(ctx, dir, *method, os.Stdin, os.Stdout) }
	case "agent run":
		action = func(dir string) error {
			return withStateLock(dir, func() error { return runAgent(ctx, dir) })
		}
	default:
		return errors.New("expected relay init/run or agent init/run")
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
	if bind != "::" {
		return errors.New("relays require IPv4 and IPv6: bind address must be ::")
	}
	allowed, err := parsePortRange(ports)
	if err != nil {
		return err
	}
	p := pairing{Host: host, TunnelPort: port, Ports: allowed}
	if err := p.validateEndpoint(); err != nil {
		return err
	}
	cert, key, err := newRelayCertificate(p.Host)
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

func initAgent(dir, file string) error {
	if file == "" {
		return errors.New("agent init requires -pairing")
	}
	var settings agentSettings
	if err := readJSON(file, &settings.Relay); err != nil {
		return err
	}
	if err := settings.validate(); err != nil {
		return err
	}
	if _, err := os.Stat(filepath.Join(dir, agentFile)); err == nil {
		return withStateLock(dir, func() error {
			var rules forwardConfig
			if err := readJSON(filepath.Join(dir, forwardsFile), &rules); err != nil {
				return err
			}
			if err := validateRules(rules.Proxies, settings.Relay.Ports); err != nil {
				return fmt.Errorf("existing forwards do not fit this relay: %w", err)
			}
			return writeJSON(filepath.Join(dir, agentFile), settings)
		})
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}
	err := initDirectory(dir, func() error {
		if err := writePrivate(filepath.Join(dir, certFile), []byte(settings.Relay.Certificate)); err != nil {
			return err
		}
		if err := writeJSON(filepath.Join(dir, agentFile), settings); err != nil {
			return err
		}
		return writeJSON(filepath.Join(dir, forwardsFile), forwardConfig{Proxies: []forward{}})
	})
	if err == nil {
		fmt.Printf("Agent paired with %s\n", settings.Relay.endpoint(settings.Relay.TunnelPort))
	}
	return err
}

func withStateLock(dir string, action func() error) error {
	file, err := os.OpenFile(filepath.Join(dir, ".lock"), os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		return err
	}
	defer file.Close()
	if err := lockState(file); err != nil {
		return fmt.Errorf("lock %s: %w", dir, err)
	}
	return action()
}

func startEngine(ctx context.Context, name, dir, config string) (<-chan error, error) {
	path, err := os.Executable()
	if err != nil {
		return nil, err
	}
	cmd := exec.CommandContext(ctx, filepath.Join(filepath.Dir(path), engineName(name)), "-c", config)
	cmd.Dir = dir
	cmd.Stdout, cmd.Stderr = log.Writer(), log.Writer()
	configureChild(cmd)
	cmd.WaitDelay = 4 * time.Second
	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("start %s: %w", name, err)
	}
	release, err := trackChild(cmd)
	if err != nil {
		_ = cmd.Process.Kill()
		_ = cmd.Wait()
		return nil, fmt.Errorf("track %s: %w", name, err)
	}
	done := make(chan error, 1)
	go func() {
		err := cmd.Wait()
		release()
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
