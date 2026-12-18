package main

import (
	"context"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"syscall"
	"time"

	"golang.org/x/sys/windows"
)

func isElevated() bool {
	return false
}

func rootUpdateDir() (string, error) {
	return "", fmt.Errorf("root update staging is only supported on Linux")
}

func waitForProcessExit(ctx context.Context, pid int, timeout time.Duration) {
	if pid <= 0 {
		return
	}
	handle, err := windows.OpenProcess(windows.SYNCHRONIZE, false, uint32(pid))
	if err != nil {
		return
	}
	defer windows.CloseHandle(handle)
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		if ctx.Err() != nil {
			return
		}
		res, err := windows.WaitForSingleObject(handle, 200)
		if err != nil || res == windows.WAIT_OBJECT_0 {
			return
		}
	}
}

// On Windows, copy forwarditd.exe to a temp file before spawning the detached applier so NSIS
// can overwrite the installed forwarditd.exe cleanly without a file-in-use sharing violation.
func launchDetachedApply(opts updateOptions) error {
	exe, err := os.Executable()
	if err != nil {
		return err
	}
	installDir := opts.installDir
	if installDir == "" {
		installDir = filepath.Dir(exe)
	}
	tmp, err := os.CreateTemp("", "forward-it-updater-*.exe")
	if err != nil {
		return err
	}
	tmpPath := tmp.Name()
	src, err := os.Open(exe)
	if err != nil {
		tmp.Close()
		_ = os.Remove(tmpPath)
		return err
	}
	_, copyErr := io.Copy(tmp, src)
	src.Close()
	closeErr := tmp.Close()
	if copyErr != nil || closeErr != nil {
		_ = os.Remove(tmpPath)
		return fmt.Errorf("stage updater helper: %v", copyErr)
	}

	args := []string{"update", "apply", "--component", opts.component, "--install-dir", installDir}
	if opts.artifact != "" {
		args = append(args, "--artifact", opts.artifact, "--sha256", opts.digest)
	}
	if opts.dir != "" {
		args = append(args, "--dir", opts.dir)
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

	cmd := exec.Command(tmpPath, args...)
	cmd.Stdin = nil
	cmd.Stdout = nil
	cmd.Stderr = nil
	cmd.SysProcAttr = &syscall.SysProcAttr{
		CreationFlags: windows.CREATE_NO_WINDOW | windows.DETACHED_PROCESS | windows.CREATE_NEW_PROCESS_GROUP,
	}
	if err := cmd.Start(); err != nil {
		_ = os.Remove(tmpPath)
		return fmt.Errorf("launch Windows updater: %w", err)
	}
	return cmd.Process.Release()
}

func platformApplyUpdate(ctx context.Context, _ string, mode, artifactPath string, opts updateOptions) error {
	if mode != "windows-user" {
		return fmt.Errorf("unsupported Windows update mode %q", mode)
	}
	installDir := opts.installDir
	if installDir == "" {
		if root, err := windows.KnownFolderPath(windows.FOLDERID_LocalAppData, 0); err == nil {
			installDir = filepath.Join(root, "Programs", "Forward It")
		}
	}
	args := []string{"/S"}
	if installDir != "" {
		// NSIS requires /D=path to be the final argument without surrounding quotes.
		args = append(args, "/D="+installDir)
	}
	cmd := exec.CommandContext(ctx, artifactPath, args...)
	cmd.SysProcAttr = &syscall.SysProcAttr{CreationFlags: windows.CREATE_NO_WINDOW}
	if out, err := cmd.CombinedOutput(); err != nil {
		return fmt.Errorf("run Windows installer: %w: %s", err, string(out))
	}
	if opts.relaunch && installDir != "" {
		app := filepath.Join(installDir, "Forward It.exe")
		if _, err := os.Stat(app); err == nil {
			relaunch := exec.Command(app)
			relaunch.SysProcAttr = &syscall.SysProcAttr{
				CreationFlags: windows.DETACHED_PROCESS | windows.CREATE_NEW_PROCESS_GROUP,
			}
			if err := relaunch.Start(); err == nil {
				_ = relaunch.Process.Release()
			}
		}
	}
	return nil
}

func rootUpdateDir() (string, error) {
	return "", fmt.Errorf("root updates require Linux")
}
