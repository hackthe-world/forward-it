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
	"path/filepath"
	"strings"
	"time"

	"golang.org/x/sys/windows"
	"golang.org/x/sys/windows/registry"
)

const startupKey = `Software\Microsoft\Windows\CurrentVersion\Run`
const startupName = "Forward It"

// The user session owns both the agent and its sign-in entry. A session-local
// event stops only this user's agent, without opening another network listener.
func platformService(args []string) (bool, error) {
	if len(args) < 2 || args[0] != "agent" || !strings.HasPrefix(args[1], "service-") {
		return false, nil
	}
	root, err := windows.KnownFolderPath(windows.FOLDERID_LocalAppData, 0)
	if err != nil {
		return true, err
	}
	dir := filepath.Join(root, "forward-it", "agent")
	flags := flag.NewFlagSet(args[1], flag.ContinueOnError)
	requested := flags.String("dir", dir, "agent state directory")
	if err := flags.Parse(args[2:]); err != nil {
		return true, err
	}
	if flags.NArg() != 0 || !strings.EqualFold(filepath.Clean(*requested), dir) {
		return true, errors.New("expected the current Windows user's Forward It state directory")
	}
	user, err := windows.GetCurrentProcessToken().GetTokenUser()
	if err != nil {
		return true, err
	}
	event, err := windows.UTF16PtrFromString(`Local\ForwardItStop-` + user.User.Sid.String())
	if err != nil {
		return true, err
	}
	switch args[1] {
	case "service-run":
		return true, withStateLock(dir, func() error { return runSession(dir, event) })
	case "service-stop", "service-suspend":
		return true, stopSession(event)
	case "service-uninstall":
		if err := stopSession(event); err != nil {
			return true, err
		}
		key, err := registry.OpenKey(registry.CURRENT_USER, startupKey, registry.SET_VALUE)
		if err == nil {
			defer key.Close()
			err = key.DeleteValue(startupName)
		}
		if errors.Is(err, registry.ErrNotExist) {
			return true, nil
		}
		return true, err
	case "service-install", "service-resume":
		return true, startSession(dir, args[1] == "service-resume")
	default:
		return true, errors.New("unknown Windows agent action")
	}
}

func startSession(dir string, resume bool) error {
	key, _, err := registry.CreateKey(registry.CURRENT_USER, startupKey, registry.QUERY_VALUE|registry.SET_VALUE)
	if err != nil {
		return err
	}
	defer key.Close()
	if resume {
		// A fresh install must wait for pairing. Preserve a removed startup entry.
		if _, _, err := key.GetStringValue(startupName); err != nil {
			if errors.Is(err, registry.ErrNotExist) {
				return nil
			}
			return err
		}
	}
	if _, err := os.Stat(filepath.Join(dir, agentFile)); err != nil {
		return err
	}
	exe, err := os.Executable()
	if err != nil {
		return err
	}
	cmd := exec.Command(exe, "agent", "service-run")
	cmd.Dir = dir
	// Do not inherit the desktop helper's pipes. The session outlives its UI.
	if err := key.SetStringValue(startupName, windows.ComposeCommandLine(cmd.Args)); err != nil {
		return fmt.Errorf("enable Forward It at sign-in: %w", err)
	}
	if err := cmd.Start(); err != nil {
		return err
	}
	defer cmd.Process.Release()
	deadline := time.Now().Add(15 * time.Second)
	for time.Now().Before(deadline) {
		if err := desktopRequest(context.Background(), dir, "status", strings.NewReader("{}"), io.Discard); err == nil {
			return nil
		}
		time.Sleep(100 * time.Millisecond)
	}
	return errors.New("Forward It could not start. Check service.log in the agent directory")
}

func runSession(dir string, event *uint16) error {
	stop, err := windows.CreateEvent(nil, 1, 0, event)
	if err != nil {
		if stop != 0 {
			windows.CloseHandle(stop)
		}
		return err
	}
	defer windows.CloseHandle(stop)
	file, err := os.OpenFile(filepath.Join(dir, "service.log"), os.O_CREATE|os.O_TRUNC|os.O_WRONLY, 0600)
	if err != nil {
		return err
	}
	defer file.Close()
	log.SetOutput(file)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan error, 1)
	go func() { done <- runAgent(ctx, dir) }()
	for {
		select {
		case err := <-done:
			if err != nil {
				log.Print(err)
			}
			return err
		default:
		}
		result, err := windows.WaitForSingleObject(stop, 200)
		if err != nil || result == windows.WAIT_OBJECT_0 {
			cancel()
			<-done
			return err
		}
	}
}

func stopSession(event *uint16) error {
	deadline := time.Now().Add(20 * time.Second)
	for time.Now().Before(deadline) {
		handle, err := windows.OpenEvent(windows.EVENT_MODIFY_STATE, false, event)
		if errors.Is(err, windows.ERROR_FILE_NOT_FOUND) {
			return nil
		}
		if err != nil {
			return err
		}
		err = windows.SetEvent(handle)
		windows.CloseHandle(handle)
		if err != nil {
			return err
		}
		time.Sleep(100 * time.Millisecond)
	}
	return errors.New("timed out waiting for the Forward It agent to stop")
}
