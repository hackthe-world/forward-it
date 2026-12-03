package main

import (
	"os"
	"os/exec"
	"syscall"
)

func platformService(_ []string) (bool, error) { return false, nil }

func lockState(file *os.File) error {
	return syscall.Flock(int(file.Fd()), syscall.LOCK_EX|syscall.LOCK_NB)
}

func engineName(name string) string { return name }

func configureChild(cmd *exec.Cmd) {
	cmd.SysProcAttr = &syscall.SysProcAttr{Pdeathsig: syscall.SIGTERM}
	cmd.Cancel = func() error { return cmd.Process.Signal(syscall.SIGTERM) }
}

func trackChild(_ *exec.Cmd) (func(), error) { return func() {}, nil }
