package main

import (
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
)

func TestScheduledApplyRequiresSavedConsent(t *testing.T) {
	root := t.TempDir()
	opts := updateOptions{component: "desktop", dir: filepath.Join(root, "agent")}
	server := httptest.NewServer(http.HandlerFunc(func(http.ResponseWriter, *http.Request) {
		t.Error("disabled timer made a network request")
	}))
	defer server.Close()
	args := []string{"update", "apply", "--component", "desktop", "--dir", opts.dir, "--api-url", server.URL}
	for _, settings := range []string{"", "invalid", `{"autoUpdate":false}`, `{"autoUpdate":true}`} {
		if settings != "" {
			if err := os.WriteFile(filepath.Join(root, "update-settings.json"), []byte(settings), 0600); err != nil {
				t.Fatal(err)
			}
		}
		want := settings == `{"autoUpdate":true}`
		if automaticUpdatesEnabled(opts) != want {
			t.Fatalf("unexpected consent for %q", settings)
		}
		if want {
			continue
		}
		t.Setenv("INVOCATION_ID", "")
		if err := runUpdateCommand(context.Background(), append(args, "--scheduled")); err != nil {
			t.Fatal(err)
		}
	}
}

func TestUpdateRequiresAuthorizationBeforeNetworkOrInstall(t *testing.T) {
	opts := updateOptions{component: "desktop", force: true}
	if _, err := downloadVerifiedUpdate(context.Background(), opts); err == nil || err.Error() != "update download requires explicit authorization" {
		t.Fatalf("unguarded download: %v", err)
	}
	if err := applyUpdate(context.Background(), opts); err == nil || err.Error() != "update installation requires explicit authorization" {
		t.Fatalf("unguarded apply: %v", err)
	}
}

func TestLegacyUpdateService(t *testing.T) {
	for _, component := range []string{"desktop", "agent", "relay"} {
		if !legacyUpdateService("0::/system.slice/forward-it-" + component + "-update.service\n") {
			t.Fatalf("missed legacy %s updater", component)
		}
	}
	if legacyUpdateService("0::/user.slice/terminal.service\n") {
		t.Fatal("manual CLI treated as timer")
	}
}
