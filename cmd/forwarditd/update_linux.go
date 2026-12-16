package main

import (
	"context"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"time"
)

func isElevated() bool {
	return os.Geteuid() == 0
}

func waitForProcessExit(ctx context.Context, pid int, timeout time.Duration) {
	if pid <= 0 {
		return
	}
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		if ctx.Err() != nil {
			return
		}
		if err := syscall.Kill(pid, 0); errors.Is(err, syscall.ESRCH) {
			return
		}
		time.Sleep(150 * time.Millisecond)
	}
}

func launchDetachedApply(opts updateOptions) error {
	exe, err := os.Executable()
	if err != nil {
		return err
	}
	args := []string{"update", "apply", "--component", opts.component}
	if opts.artifact != "" {
		args = append(args, "--artifact", opts.artifact)
	}
	if opts.dir != "" {
		args = append(args, "--dir", opts.dir)
	}
	if opts.installDir != "" {
		args = append(args, "--install-dir", opts.installDir)
	}
	if opts.waitPID > 0 {
		args = append(args, "--wait-pid", strconv.Itoa(opts.waitPID))
	}
	if opts.relaunch {
		args = append(args, "--relaunch")
	}
	if opts.force {
		args = append(args, "--force")
	}
	if opts.apiURL != "" {
		args = append(args, "--api-url", opts.apiURL)
	}
	cmd := exec.Command(exe, args...)
	cmd.Stdin = nil
	cmd.Stdout = nil
	cmd.Stderr = nil
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	if err := cmd.Start(); err != nil {
		return fmt.Errorf("launch updater: %w", err)
	}
	return cmd.Process.Release()
}

func platformApplyUpdate(ctx context.Context, component, mode, artifactPath string, opts updateOptions) error {
	switch mode {
	case "linux-user":
		tmp, err := os.MkdirTemp("", "forward-it-update-*")
		if err != nil {
			return err
		}
		defer os.RemoveAll(tmp)
		extracted, err := extractTarGz(artifactPath, tmp)
		if err != nil {
			return err
		}
		script := filepath.Join(extracted, "install.sh")
		if _, err := os.Stat(script); err != nil {
			return fmt.Errorf("update archive missing install.sh: %w", err)
		}
		cmd := exec.CommandContext(ctx, "bash", script)
		if out, err := cmd.CombinedOutput(); err != nil {
			return fmt.Errorf("run install.sh: %w: %s", err, string(out))
		}
		if opts.relaunch {
			installRoot := opts.installDir
			if installRoot == "" {
				dataRoot := os.Getenv("XDG_DATA_HOME")
				if dataRoot == "" {
					if home, hErr := os.UserHomeDir(); hErr == nil {
						dataRoot = filepath.Join(home, ".local", "share")
					}
				}
				installRoot = filepath.Join(dataRoot, "forward-it", "app")
			}
			app := filepath.Join(installRoot, "forward-it")
			relaunch := exec.Command(app)
			relaunch.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
			if err := relaunch.Start(); err == nil {
				_ = relaunch.Process.Release()
			}
		}
		return nil

	case "linux-deb":
		if !isElevated() {
			return fmt.Errorf("installing %s requires root privileges; run: sudo apt install %s", filepath.Base(artifactPath), artifactPath)
		}
		cmd := exec.CommandContext(ctx, "apt-get", "install", "-y", "--allow-downgrades", artifactPath)
		if out, err := cmd.CombinedOutput(); err != nil {
			return fmt.Errorf("apt-get install: %w: %s", err, string(out))
		}
		return nil

	case "headless":
		if !isElevated() {
			return errors.New("headless client updates must run as root")
		}
		cmd := exec.CommandContext(ctx, "bash", artifactPath)
		if out, err := cmd.CombinedOutput(); err != nil {
			return fmt.Errorf("run headless updater: %w: %s", err, string(out))
		}
		return nil

	case "relay":
		if !isElevated() {
			return errors.New("relay server updates must run as root")
		}
		if strings.HasSuffix(artifactPath, ".sh") {
			cmd := exec.CommandContext(ctx, "bash", artifactPath, "--upgrade")
			if out, err := cmd.CombinedOutput(); err != nil {
				return fmt.Errorf("run relay updater: %w: %s", err, string(out))
			}
			return nil
		}
		tmp, err := os.MkdirTemp("", "forward-it-relay-update-*")
		if err != nil {
			return err
		}
		defer os.RemoveAll(tmp)
		extracted, err := extractTarGz(artifactPath, tmp)
		if err != nil {
			return err
		}
		script := filepath.Join(extracted, "install-relay.sh")
		if _, err := os.Stat(script); err != nil {
			return fmt.Errorf("update archive missing install-relay.sh: %w", err)
		}
		cmd := exec.CommandContext(ctx, "bash", script, "--upgrade")
		if out, err := cmd.CombinedOutput(); err != nil {
			return fmt.Errorf("run install-relay.sh --upgrade: %w: %s", err, string(out))
		}
		return nil

	default:
		return fmt.Errorf("unsupported Linux update mode %q for %q", mode, component)
	}
}
