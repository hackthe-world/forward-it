package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestSemverParsingAndComparison(t *testing.T) {
	a, err := parseSemver("v0.4.2")
	if err != nil {
		t.Fatal(err)
	}
	b, err := parseSemver("0.5.0")
	if err != nil {
		t.Fatal(err)
	}
	c, err := parseSemver("v0.10.0")
	if err != nil {
		t.Fatal(err)
	}
	if compareSemver(a, b) >= 0 || compareSemver(b, c) >= 0 || compareSemver(b, b) != 0 {
		t.Fatalf("unexpected semver ordering: %v %v %v", a, b, c)
	}
	for _, bad := range []string{"", "0.5", "0.5.0-beta.1", "v1.2.x", "latest"} {
		if _, err := parseSemver(bad); err == nil {
			t.Fatalf("expected invalid semver %q to fail", bad)
		}
	}
}

func TestParseSHA256SumsAndURLValidation(t *testing.T) {
	digest := strings.Repeat("a", 64)
	sums, err := parseSHA256Sums([]byte(fmt.Sprintf("%s  Forward-It-Linux.sh\n%s *Forward-It-Windows-x64.exe\n", digest, digest)))
	if err != nil {
		t.Fatal(err)
	}
	if sums["Forward-It-Linux.sh"] != digest || sums["Forward-It-Windows-x64.exe"] != digest {
		t.Fatalf("unexpected parsed sums: %#v", sums)
	}
	if _, err := parseSHA256Sums([]byte("notahash file.bin\n")); err == nil {
		t.Fatal("expected malformed digest to fail")
	}
	if _, err := validateUpdateURL("http://example.com/release", true); err == nil {
		t.Fatal("non-loopback http URL must be rejected")
	}
	if _, err := validateUpdateURL("https://github.com/hackthe-world/forward-it", false); err != nil {
		t.Fatalf("valid https URL rejected: %v", err)
	}
	if _, err := validateUpdateURL("http://127.0.0.1:8080/latest", true); err != nil {
		t.Fatalf("loopback test URL rejected: %v", err)
	}
}

func TestExtractTarGzRejectsTraversalAndSymlinks(t *testing.T) {
	makeTar := func(t *testing.T, fn func(*tar.Writer)) string {
		t.Helper()
		var buf bytes.Buffer
		gz := gzip.NewWriter(&buf)
		tw := tar.NewWriter(gz)
		fn(tw)
		if err := tw.Close(); err != nil {
			t.Fatal(err)
		}
		if err := gz.Close(); err != nil {
			t.Fatal(err)
		}
		path := filepath.Join(t.TempDir(), "test.tar.gz")
		if err := os.WriteFile(path, buf.Bytes(), 0600); err != nil {
			t.Fatal(err)
		}
		return path
	}

	traversal := makeTar(t, func(tw *tar.Writer) {
		_ = tw.WriteHeader(&tar.Header{Name: "../escape.sh", Mode: 0755, Size: 2, Typeflag: tar.TypeReg})
		_, _ = tw.Write([]byte("hi"))
	})
	if _, err := extractTarGz(traversal, t.TempDir()); err == nil {
		t.Fatal("expected path traversal archive to fail")
	}

	symlink := makeTar(t, func(tw *tar.Writer) {
		_ = tw.WriteHeader(&tar.Header{Name: "pkg/link", Linkname: "/etc/passwd", Typeflag: tar.TypeSymlink})
	})
	if _, err := extractTarGz(symlink, t.TempDir()); err == nil {
		t.Fatal("expected symlink archive to fail")
	}

	valid := makeTar(t, func(tw *tar.Writer) {
		_ = tw.WriteHeader(&tar.Header{Name: "pkg/install.sh", Mode: 0755, Size: 12, Typeflag: tar.TypeReg})
		_, _ = tw.Write([]byte("#!/bin/sh\nok"))
	})
	outDir, err := extractTarGz(valid, t.TempDir())
	if err != nil {
		t.Fatalf("valid archive failed: %v", err)
	}
	data, err := os.ReadFile(filepath.Join(outDir, "install.sh"))
	if err != nil || string(data) != "#!/bin/sh\nok" {
		t.Fatalf("unexpected extracted content: %q (%v)", string(data), err)
	}
}

func TestUpdateCheckDownloadVerifyAndRedirectTokenStripping(t *testing.T) {
	if runtime.GOOS != "linux" && runtime.GOOS != "windows" {
		t.Skip("unsupported OS")
	}
	assetName, err := expectedAssetName("desktop", func() string {
		if runtime.GOOS == "windows" {
			return "windows-user"
		}
		return "linux-user"
	}(), "9.9.9")
	if err != nil {
		t.Fatal(err)
	}

	payload := []byte("verified-forward-it-release-payload")
	sumBytes := sha256.Sum256(payload)
	goodDigest := hex.EncodeToString(sumBytes[:])
	sumsContent := fmt.Sprintf("%s  %s\n", goodDigest, assetName)

	// Separate "blob CDN" server on a distinct loopback port to prove Authorization is stripped on cross-host redirect.
	var blobSawAuth string
	blobServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		blobSawAuth = r.Header.Get("Authorization")
		_, _ = w.Write(payload)
	}))
	defer blobServer.Close()

	var apiServer *httptest.Server
	serveTampered := false
	apiServer = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/latest":
			release := githubRelease{
				TagName: "v9.9.9",
				HTMLURL: "https://github.com/hackthe-world/forward-it/releases/tag/v9.9.9",
				Body:    "Release notes",
				Assets: []githubAsset{
					{Name: checksumsAssetName, URL: apiServer.URL + "/assets/sums", BrowserDownloadURL: apiServer.URL + "/assets/sums"},
					{Name: assetName, URL: apiServer.URL + "/assets/pkg", BrowserDownloadURL: apiServer.URL + "/assets/pkg"},
				},
			}
			_ = json.NewEncoder(w).Encode(release)
		case "/assets/sums":
			_, _ = w.Write([]byte(sumsContent))
		case "/assets/pkg":
			if serveTampered {
				_, _ = w.Write([]byte("tampered-bytes"))
				return
			}
			http.Redirect(w, r, blobServer.URL+"/signed-blob", http.StatusFound)
		default:
			http.NotFound(w, r)
		}
	}))
	defer apiServer.Close()

	cacheRoot := t.TempDir()
	opts := updateOptions{
		component: "desktop",
		apiURL:    apiServer.URL + "/latest",
		token:     "secret-test-token",
		dir:       cacheRoot,
	}

	check, err := checkForUpdate(context.Background(), opts)
	if err != nil {
		t.Fatalf("checkForUpdate failed: %v", err)
	}
	if !check.UpdateAvailable || check.LatestVersion != "9.9.9" || check.Asset != assetName {
		t.Fatalf("unexpected check result: %+v", check)
	}

	opts.authorized = true
	dl, err := downloadVerifiedUpdate(context.Background(), opts)
	if err != nil {
		t.Fatalf("downloadVerifiedUpdate failed: %v", err)
	}
	if dl.SHA256 != goodDigest {
		t.Fatalf("expected digest %s, got %s", goodDigest, dl.SHA256)
	}
	if blobSawAuth != "" {
		t.Fatalf("Authorization header leaked across hosts on redirect: %q", blobSawAuth)
	}
	got, err := os.ReadFile(dl.ArtifactPath)
	if err != nil || !bytes.Equal(got, payload) {
		t.Fatalf("unexpected downloaded file content: %q (%v)", string(got), err)
	}

	// Tampered asset must fail SHA-256 verification and delete the file.
	serveTampered = true
	if _, err := downloadVerifiedUpdate(context.Background(), opts); err == nil || !strings.Contains(err.Error(), "SHA-256 mismatch") {
		t.Fatalf("expected SHA-256 mismatch error, got: %v", err)
	}
}

func TestExpectedAssetNamesSeparateClientAndServer(t *testing.T) {
	if runtime.GOARCH != "amd64" && runtime.GOARCH != "arm64" {
		t.Skip("unsupported arch")
	}
	if got, err := expectedAssetName("relay", "relay", "0.5.2"); err != nil || got != "Forward-It-Relay.sh" {
		t.Fatalf("unexpected relay asset: %q (%v)", got, err)
	}
	if got, err := expectedAssetName("headless", "headless", "0.5.2"); err != nil || got != "Forward-It-Linux.sh" {
		t.Fatalf("unexpected headless asset: %q (%v)", got, err)
	}
	if got, err := expectedAssetName("desktop", "linux-user", "0.5.2"); err != nil || got != "Forward-It-Linux.sh" {
		t.Fatalf("unexpected linux-user asset: %q (%v)", got, err)
	}
	if got, err := expectedAssetName("desktop", "linux-deb", "0.5.2"); err != nil || got != fmt.Sprintf("Forward-It-Linux-%s.deb", runtime.GOARCH) {
		t.Fatalf("unexpected linux-deb asset: %q (%v)", got, err)
	}
}
