package main

import (
	"context"
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestUpdateRejectsReplacedArtifact(t *testing.T) {
	path := filepath.Join(t.TempDir(), "Forward-It-Linux.sh")
	data := []byte("original")
	if err := os.WriteFile(path, data, 0600); err != nil {
		t.Fatal(err)
	}
	opts := updateOptions{
		component:  "desktop",
		authorized: true,
		artifact:   path,
		digest:     fmt.Sprintf("%x", sha256.Sum256(data)),
	}
	if err := os.WriteFile(path, []byte("exit 0"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := applyUpdate(context.Background(), opts); err == nil || !strings.Contains(err.Error(), "SHA-256 mismatch") {
		t.Fatalf("expected apply-time digest failure, got %v", err)
	}
}

func TestUpdateRejectsServiceWritableDirectory(t *testing.T) {
	dir := t.TempDir()
	if err := os.Chmod(dir, 0777); err != nil {
		t.Fatal(err)
	}
	path := filepath.Join(dir, "Forward-It-Relay.sh")
	if err := os.WriteFile(path, []byte("exit 0"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := checkRootUpdate(path); err == nil {
		t.Fatal("accepted relay artifact outside private staging")
	}
}

func TestUpdateOwnershipAndMode(t *testing.T) {
	dir := t.TempDir()
	if err := os.Chmod(dir, 0700); err != nil {
		t.Fatal(err)
	}
	if err := checkUpdateMode(dir, os.ModeDir|0700); (err == nil) != isElevated() {
		t.Fatalf("unexpected ownership check result: %v", err)
	}
	if err := os.Chmod(dir, 0777); err != nil {
		t.Fatal(err)
	}
	if err := checkUpdateMode(dir, os.ModeDir|0700); err == nil {
		t.Fatal("accepted writable staging directory")
	}
	link := filepath.Join(dir, "link")
	if err := os.Symlink(dir, link); err != nil {
		t.Fatal(err)
	}
	if err := checkUpdateMode(link, os.ModeDir|0700); err == nil {
		t.Fatal("accepted staging symlink")
	}
}
