package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"

	"golang.org/x/sys/windows"
	"golang.org/x/sys/windows/svc"
	"golang.org/x/sys/windows/svc/mgr"
)

const serviceName = "ForwardItAgent"

func platformService(args []string) (bool, error) {
	if len(args) < 2 || args[0] != "agent" || !strings.HasPrefix(args[1], "service-") {
		return false, nil
	}
	flags := flag.NewFlagSet(args[1], flag.ContinueOnError)
	dir := flags.String("dir", "", "agent state directory")
	if err := flags.Parse(args[2:]); err != nil {
		return true, err
	}
	switch args[1] {
	case "service-run":
		logFile, err := os.OpenFile(filepath.Join(*dir, "service.log"), os.O_CREATE|os.O_TRUNC|os.O_WRONLY, 0600)
		if err != nil {
			return true, err
		}
		defer logFile.Close()
		log.SetOutput(logFile)
		return true, svc.Run(serviceName, agentService{*dir})
	case "service-install", "service-stop", "service-resume", "service-suspend", "service-uninstall":
		return true, manageService(args[1], *dir)
	default:
		return true, errors.New("unknown Windows service action")
	}
}

type agentService struct{ dir string }

func (s agentService) Execute(_ []string, requests <-chan svc.ChangeRequest, status chan<- svc.Status) (bool, uint32) {
	status <- svc.Status{State: svc.StartPending, WaitHint: 5000}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan error, 1)
	go func() { done <- withStateLock(s.dir, func() error { return runAgent(ctx, s.dir) }) }()
	current := svc.Status{State: svc.Running, Accepts: svc.AcceptStop | svc.AcceptShutdown}
	status <- current
	for {
		select {
		case err := <-done:
			if err != nil {
				log.Print(err)
				return false, uint32(windows.ERROR_GEN_FAILURE)
			}
			return false, 0
		case req := <-requests:
			switch req.Cmd {
			case svc.Interrogate:
				status <- current
			case svc.Stop, svc.Shutdown:
				status <- svc.Status{State: svc.StopPending, WaitHint: 5000}
				cancel()
				<-done
				return false, 0
			}
		}
	}
}

func manageService(action, dir string) error {
	manager, err := mgr.Connect()
	if err != nil {
		return err
	}
	defer manager.Disconnect()

	service, err := manager.OpenService(serviceName)
	missing := errors.Is(err, windows.ERROR_SERVICE_DOES_NOT_EXIST)
	if missing && action != "service-install" {
		return nil
	}
	var installed bool
	if missing {
		if err := checkAgentDirectory(dir); err != nil {
			return err
		}
		path, pathErr := os.Executable()
		if pathErr != nil {
			return pathErr
		}
		service, err = manager.CreateService(serviceName, path, mgr.Config{
			DisplayName:      "Forward It Agent",
			Description:      "Maintains the outbound Forward It connection and local forwards.",
			ServiceStartName: `NT AUTHORITY\LocalService`,
			StartType:        mgr.StartAutomatic,
			SidType:          windows.SERVICE_SID_TYPE_UNRESTRICTED,
		}, "agent", "service-run", "--dir", dir)
		installed = err == nil
	}
	if err != nil {
		return err
	}
	defer service.Close()

	switch action {
	case "service-install":
		if err := checkAgentDirectory(dir); err != nil {
			return err
		}
		if err := verifyOperator(service, dir); err != nil {
			return err
		}
		if err := grantServiceAccess(dir); err != nil {
			if installed {
				err = errors.Join(err, service.Delete())
			}
			return err
		}
		if err := service.SetRecoveryActions([]mgr.RecoveryAction{{Type: mgr.ServiceRestart, Delay: 3 * time.Second}}, 300); err != nil {
			if installed {
				err = errors.Join(err, service.Delete())
			}
			return fmt.Errorf("configure Windows service recovery: %w", err)
		}
		if err := startService(service); err != nil {
			return fmt.Errorf("start Windows service: %w", err)
		}
	case "service-stop":
		if err := verifyOperator(service, dir); err != nil {
			return err
		}
		return stopService(service)
	case "service-resume":
		return startService(service)
	case "service-suspend", "service-uninstall":
		if err := stopService(service); err != nil {
			return err
		}
		if action == "service-uninstall" {
			return service.Delete()
		}
	}
	return nil
}

func checkAgentDirectory(dir string) error {
	if !filepath.IsAbs(dir) {
		return errors.New("the agent state directory must be an absolute path")
	}
	path, err := filepath.EvalSymlinks(dir)
	if err != nil {
		return err
	}
	if !strings.EqualFold(filepath.Clean(dir), filepath.Clean(path)) {
		return errors.New("agent state must be stored in a regular directory")
	}
	return nil
}

func verifyOperator(service *mgr.Service, dir string) error {
	cfg, err := service.Config()
	if err != nil {
		return err
	}
	args, err := windows.DecomposeCommandLine(cfg.BinaryPathName)
	if err != nil {
		return err
	}
	if len(args) != 5 || args[3] != "--dir" || !strings.EqualFold(filepath.Clean(args[4]), filepath.Clean(dir)) {
		return errors.New("the Windows Forward It service is already paired with a different operator")
	}
	return nil
}

func grantServiceAccess(dir string) error {
	sid, _, _, err := windows.LookupSID("", `NT SERVICE\`+serviceName)
	if err != nil {
		return err
	}
	systemDir, err := windows.GetSystemDirectory()
	if err != nil {
		return err
	}
	grant := func(path, rights string) error {
		output, err := exec.Command(filepath.Join(systemDir, "icacls.exe"), path, "/grant", "*"+sid.String()+":"+rights).CombinedOutput()
		if err != nil {
			return fmt.Errorf("grant service access: %w: %s", err, strings.TrimSpace(string(output)))
		}
		return nil
	}
	if err := grant(dir, "(OI)(CI)M"); err != nil {
		return err
	}
	for _, name := range []string{agentFile, forwardsFile, certFile, ".lock", "service.log", engineFile, controlFile} {
		path := filepath.Join(dir, name)
		info, err := os.Lstat(path)
		if errors.Is(err, os.ErrNotExist) {
			continue
		}
		if err != nil {
			return err
		}
		if !info.Mode().IsRegular() {
			return fmt.Errorf("%s must be a regular file", name)
		}
		if err := grant(path, "M"); err != nil {
			return err
		}
	}
	return nil
}

func startService(service *mgr.Service) error {
	err := service.Start()
	if errors.Is(err, windows.ERROR_SERVICE_ALREADY_RUNNING) {
		return nil
	}
	return err
}

func stopService(service *mgr.Service) error {
	_, err := service.Control(svc.Stop)
	if errors.Is(err, windows.ERROR_SERVICE_NOT_ACTIVE) {
		return nil
	}
	if err != nil && !errors.Is(err, windows.ERROR_SERVICE_CANNOT_ACCEPT_CTRL) {
		return err
	}
	until := time.Now().Add(20 * time.Second)
	for time.Now().Before(until) {
		status, err := service.Query()
		if err != nil {
			return err
		}
		if status.State == svc.Stopped {
			return nil
		}
		if status.State == svc.Running {
			if _, err := service.Control(svc.Stop); err != nil {
				return err
			}
		}
		time.Sleep(200 * time.Millisecond)
	}
	return errors.New("Windows timed out stopping Forward It")
}
