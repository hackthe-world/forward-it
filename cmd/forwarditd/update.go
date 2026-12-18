package main

import (
	"archive/tar"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"crypto/subtle"
	"crypto/tls"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"time"
)

const (
	defaultUpdateRepo   = "hackthe-world/forward-it"
	maxMetadataBytes    = 2 << 20   // 2 MiB
	maxArtifactBytes    = 512 << 20 // 512 MiB
	maxTarEntryBytes    = 128 << 20 // 128 MiB
	maxTarEntries       = 256
	checksumsAssetName  = "SHA256SUMS"
	updateTokenFileName = "update-token"
)

type updateCheckResult struct {
	Component       string `json:"component"`
	InstallMode     string `json:"installMode"`
	CurrentVersion  string `json:"currentVersion"`
	LatestVersion   string `json:"latestVersion"`
	UpdateAvailable bool   `json:"updateAvailable"`
	CanAutoApply    bool   `json:"canAutoApply"`
	Asset           string `json:"asset"`
	ReleaseURL      string `json:"releaseUrl"`
	Notes           string `json:"notes,omitempty"`
}

type updateDownloadResult struct {
	updateCheckResult
	ArtifactPath string `json:"artifactPath"`
	SHA256       string `json:"sha256"`
}

type githubRelease struct {
	TagName    string        `json:"tag_name"`
	Draft      bool          `json:"draft"`
	Prerelease bool          `json:"prerelease"`
	HTMLURL    string        `json:"html_url"`
	Body       string        `json:"body"`
	Assets     []githubAsset `json:"assets"`
}

type githubAsset struct {
	Name               string `json:"name"`
	URL                string `json:"url"`
	BrowserDownloadURL string `json:"browser_download_url"`
	Size               int64  `json:"size"`
}

type updateOptions struct {
	component  string
	repo       string
	apiURL     string
	token      string
	dir        string
	installDir string
	artifact   string
	digest     string
	jsonOut    bool
	force      bool
	relaunch   bool
	waitPID    int
	authorized bool
	expected   string
}

func automaticUpdatesEnabled(opts updateOptions) bool {
	component, _, _, err := resolveComponentAndMode(opts.component)
	if err != nil {
		return false
	}
	var root string
	switch component {
	case "headless":
		root = "/opt/forward-it-agent"
	case "relay":
		root = "/opt/forward-it"
	case "desktop":
		dir := opts.dir
		if dir == "" {
			dir, err = defaultDesktopAgentDir()
			if err != nil {
				return false
			}
		}
		root = filepath.Dir(dir)
	default:
		return false
	}
	data, err := os.ReadFile(filepath.Join(root, "update-settings.json"))
	var prefs struct {
		AutoUpdate bool `json:"autoUpdate"`
	}
	return err == nil && json.Unmarshal(data, &prefs) == nil && prefs.AutoUpdate
}

// Legacy units ran plain "update apply". A terminal can also inherit
// INVOCATION_ID, so identify the actual update service when procfs is available.
func legacyUpdateService(cgroup string) bool {
	for _, line := range strings.Split(cgroup, "\n") {
		switch filepath.Base(line) {
		case "forward-it-desktop-update.service", "forward-it-agent-update.service", "forward-it-relay-update.service":
			return true
		}
	}
	return false
}

func runUpdateCommand(ctx context.Context, args []string) error {
	if len(args) < 2 {
		return errors.New("expected update check, update download, update apply, or update launch-apply")
	}
	sub := args[1]
	flags := flag.NewFlagSet("update "+sub, flag.ContinueOnError)
	opts := updateOptions{}
	scheduled := flags.Bool("scheduled", false, "require persisted automatic update consent")
	flags.StringVar(&opts.expected, "expected-version", "", "only download this reviewed version")
	flags.StringVar(&opts.component, "component", "auto", "target component: auto, desktop, headless, or relay")
	flags.StringVar(&opts.repo, "repo", envOr("FORWARD_IT_UPDATE_REPO", defaultUpdateRepo), "GitHub owner/repo for releases")
	flags.StringVar(&opts.apiURL, "api-url", os.Getenv("FORWARD_IT_UPDATE_API_URL"), "override latest release API URL")
	flags.StringVar(&opts.token, "token", "", "optional GitHub token for private repositories")
	flags.StringVar(&opts.dir, "dir", "", "optional state directory for update-token lookup and staging")
	flags.StringVar(&opts.installDir, "install-dir", "", "override desktop installation directory")
	flags.StringVar(&opts.artifact, "artifact", "", "pre-verified artifact path (used by launch-apply)")
	flags.StringVar(&opts.digest, "sha256", "", "expected digest from release SHA256SUMS")
	flags.BoolVar(&opts.jsonOut, "json", false, "emit machine-readable JSON")
	flags.BoolVar(&opts.force, "force", false, "apply even if the latest version is not newer")
	flags.BoolVar(&opts.relaunch, "relaunch", false, "relaunch desktop app after applying")
	flags.IntVar(&opts.waitPID, "wait-pid", 0, "wait for this PID to exit before applying")

	if err := flags.Parse(args[2:]); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			return nil
		}
		return err
	}
	if flags.NArg() != 0 {
		return fmt.Errorf("unexpected argument %q", flags.Arg(0))
	}

	// Older systemd units ran plain "update apply" without --scheduled.
	legacyTimer := false
	if runtime.GOOS == "linux" && sub == "apply" && opts.artifact == "" && !*scheduled {
		cgroup, err := os.ReadFile("/proc/self/cgroup")
		legacyTimer = legacyUpdateService(string(cgroup)) || (err != nil && os.Getenv("INVOCATION_ID") != "")
	}
	if (*scheduled || legacyTimer) && !automaticUpdatesEnabled(opts) {
		return nil
	}

	switch sub {
	case "check":
		res, err := checkForUpdate(ctx, opts)
		if err != nil {
			return err
		}
		return printUpdateOutput(opts.jsonOut, res, func() {
			if res.UpdateAvailable {
				fmt.Printf("Update available for %s (%s): %s -> %s (%s)\n",
					res.Component, res.InstallMode, res.CurrentVersion, res.LatestVersion, res.Asset)
			} else {
				fmt.Printf("Forward It %s (%s) is up to date (%s).\n",
					res.Component, res.InstallMode, res.CurrentVersion)
			}
		})

	case "download":
		opts.authorized = true
		res, err := downloadVerifiedUpdate(ctx, opts)
		if err != nil {
			return err
		}
		return printUpdateOutput(opts.jsonOut, res, func() {
			if res.ArtifactPath == "" {
				fmt.Printf("No update available for %s (%s).\n", res.Component, res.CurrentVersion)
				return
			}
			fmt.Printf("Verified %s (%s) at %s\n", res.Asset, res.SHA256[:12], res.ArtifactPath)
		})

	case "apply":
		opts.authorized = true
		return withUpdateLock(opts, func() error {
			return applyUpdate(ctx, opts)
		})

	case "launch-apply":
		return launchDetachedApply(opts)

	default:
		return fmt.Errorf("unknown update command %q (expected check, download, apply, or launch-apply)", sub)
	}
}

func printUpdateOutput(asJSON bool, value any, human func()) error {
	if asJSON {
		enc := json.NewEncoder(os.Stdout)
		enc.SetIndent("", "  ")
		return enc.Encode(value)
	}
	human()
	return nil
}

func envOr(key, fallback string) string {
	if v := strings.TrimSpace(os.Getenv(key)); v != "" {
		return v
	}
	return fallback
}

func resolveComponentAndMode(requested string) (component string, mode string, canAutoApply bool, err error) {
	exe, exeErr := os.Executable()
	if exeErr == nil {
		if resolved, rErr := filepath.EvalSymlinks(exe); rErr == nil {
			exe = resolved
		}
	}
	exeDir := filepath.Dir(exe)

	switch strings.ToLower(strings.TrimSpace(requested)) {
	case "", "auto":
		if runtime.GOOS == "windows" {
			return "desktop", "windows-user", true, nil
		}
		if exeDir == "/opt/forward-it-agent" {
			return "headless", "headless", isElevated(), nil
		}
		if exeDir == "/opt/forward-it" {
			if _, statErr := os.Stat(filepath.Join(exeDir, "forward-it")); statErr == nil {
				return "desktop", "linux-deb", isElevated(), nil
			}
			return "relay", "relay", isElevated(), nil
		}
		return "desktop", "linux-user", true, nil
	case "desktop":
		if runtime.GOOS == "windows" {
			return "desktop", "windows-user", true, nil
		}
		if exeDir == "/opt/forward-it" {
			return "desktop", "linux-deb", isElevated(), nil
		}
		return "desktop", "linux-user", true, nil
	case "headless":
		if runtime.GOOS != "linux" {
			return "", "", false, errors.New("headless client updates are only supported on Linux")
		}
		return "headless", "headless", isElevated(), nil
	case "relay":
		if runtime.GOOS != "linux" {
			return "", "", false, errors.New("relay server updates are only supported on Linux")
		}
		return "relay", "relay", isElevated(), nil
	default:
		return "", "", false, fmt.Errorf("unknown component %q (expected auto, desktop, headless, or relay)", requested)
	}
}

func expectedAssetName(component, mode, latestVersion string) (string, error) {
	arch := runtime.GOARCH
	switch mode {
	case "windows-user":
		if arch != "amd64" {
			return "", fmt.Errorf("unsupported Windows architecture %q", arch)
		}
		return "Forward-It-Windows-x64.exe", nil
	case "headless":
		if arch != "amd64" && arch != "arm64" {
			return "", fmt.Errorf("unsupported Linux architecture %q", arch)
		}
		return "Forward-It-Linux.sh", nil
	case "relay":
		if arch != "amd64" && arch != "arm64" {
			return "", fmt.Errorf("unsupported Linux architecture %q", arch)
		}
		return "Forward-It-Relay.sh", nil
	case "linux-user":
		if arch != "amd64" && arch != "arm64" {
			return "", fmt.Errorf("unsupported Linux architecture %q", arch)
		}
		return "Forward-It-Linux.sh", nil
	case "linux-deb":
		if arch != "amd64" && arch != "arm64" {
			return "", fmt.Errorf("unsupported Linux architecture %q", arch)
		}
		return fmt.Sprintf("Forward-It-Linux-%s.deb", arch), nil
	default:
		return "", fmt.Errorf("unsupported install mode %q for component %q", mode, component)
	}
}

func resolveToken(opts updateOptions, component string) string {
	if t := strings.TrimSpace(opts.token); t != "" {
		return t
	}
	for _, key := range []string{"FORWARD_IT_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"} {
		if t := strings.TrimSpace(os.Getenv(key)); t != "" {
			return t
		}
	}
	candidates := make([]string, 0, 4)
	if opts.dir != "" {
		candidates = append(candidates, filepath.Join(opts.dir, updateTokenFileName))
	}
	switch component {
	case "relay":
		candidates = append(candidates, filepath.Join("/var/lib/forward-it/relay", updateTokenFileName))
	case "headless":
		candidates = append(candidates, filepath.Join("/var/lib/forward-it-agent/agent", updateTokenFileName))
	case "desktop":
		if dir, err := defaultDesktopAgentDir(); err == nil {
			candidates = append(candidates, filepath.Join(dir, updateTokenFileName))
			candidates = append(candidates, filepath.Join(filepath.Dir(dir), updateTokenFileName))
		}
	}
	for _, path := range candidates {
		data, err := os.ReadFile(path)
		if err == nil {
			if t := strings.TrimSpace(string(data)); t != "" {
				return t
			}
		}
	}
	return ""
}

func defaultDesktopAgentDir() (string, error) {
	if runtime.GOOS == "windows" {
		root := os.Getenv("LOCALAPPDATA")
		if root == "" {
			return "", errors.New("LOCALAPPDATA is unset")
		}
		return filepath.Join(root, "forward-it", "agent"), nil
	}
	root := os.Getenv("XDG_STATE_HOME")
	if root == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return "", err
		}
		root = filepath.Join(home, ".local", "state")
	}
	return filepath.Join(root, "forward-it", "agent"), nil
}

func updateCacheDir(opts updateOptions, component string) (string, error) {
	if isElevated() {
		return rootUpdateDir()
	}
	if opts.dir != "" {
		dir := filepath.Join(opts.dir, "updates")
		return dir, os.MkdirAll(dir, 0700)
	}
	switch component {
	case "headless":
		dir := "/var/lib/forward-it-agent/updates"
		if err := os.MkdirAll(dir, 0700); err == nil {
			return dir, nil
		}
	}
	base, err := os.UserCacheDir()
	if err != nil || base == "" {
		base = os.TempDir()
	}
	dir := filepath.Join(base, "forward-it", "updates")
	return dir, os.MkdirAll(dir, 0700)
}

func withUpdateLock(opts updateOptions, action func() error) error {
	component, _, _, err := resolveComponentAndMode(opts.component)
	if err != nil {
		return err
	}
	dir, err := updateCacheDir(opts, component)
	if err != nil {
		return err
	}
	return withStateLock(dir, action)
}

func parseSemver(raw string) ([3]int, error) {
	s := strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(raw), "v"))
	parts := strings.Split(s, ".")
	if len(parts) != 3 {
		return [3]int{}, fmt.Errorf("invalid semantic version %q", raw)
	}
	var out [3]int
	for i, p := range parts {
		if p == "" {
			return [3]int{}, fmt.Errorf("invalid semantic version %q", raw)
		}
		for _, ch := range p {
			if ch < '0' || ch > '9' {
				return [3]int{}, fmt.Errorf("invalid semantic version %q", raw)
			}
		}
		v, err := strconv.Atoi(p)
		if err != nil || v < 0 {
			return [3]int{}, fmt.Errorf("invalid semantic version %q", raw)
		}
		out[i] = v
	}
	return out, nil
}

func compareSemver(a, b [3]int) int {
	for i := range 3 {
		if a[i] < b[i] {
			return -1
		}
		if a[i] > b[i] {
			return 1
		}
	}
	return 0
}

func validateUpdateURL(raw string, allowLoopbackHTTP bool) (*url.URL, error) {
	parsed, err := url.Parse(strings.TrimSpace(raw))
	if err != nil {
		return nil, fmt.Errorf("invalid update URL: %w", err)
	}
	if parsed.Host == "" {
		return nil, errors.New("update URL must include a host")
	}
	if parsed.Scheme == "https" {
		return parsed, nil
	}
	if allowLoopbackHTTP && parsed.Scheme == "http" && isLoopbackHost(parsed.Hostname()) {
		return parsed, nil
	}
	return nil, fmt.Errorf("update URL must use https (got %q)", parsed.Scheme)
}

func isLoopbackHost(host string) bool {
	if strings.EqualFold(host, "localhost") {
		return true
	}
	ip, err := netip.ParseAddr(host)
	return err == nil && ip.IsLoopback()
}

func newUpdateHTTPClient(allowLoopbackHTTP bool, timeout time.Duration) *http.Client {
	return &http.Client{
		Timeout: timeout,
		Transport: &http.Transport{
			Proxy: http.ProxyFromEnvironment,
			DialContext: (&net.Dialer{
				Timeout:   15 * time.Second,
				KeepAlive: 30 * time.Second,
			}).DialContext,
			TLSClientConfig: &tls.Config{MinVersion: tls.VersionTLS13},
		},
		CheckRedirect: func(req *http.Request, via []*http.Request) error {
			if len(via) >= 5 {
				return errors.New("too many redirects")
			}
			if _, err := validateUpdateURL(req.URL.String(), allowLoopbackHTTP); err != nil {
				return err
			}
			// Never leak Authorization tokens across hosts (also required for GitHub S3/blob redirects).
			if len(via) > 0 && !strings.EqualFold(req.URL.Host, via[0].URL.Host) {
				req.Header.Del("Authorization")
			}
			return nil
		},
	}
}

func releaseAPIURL(opts updateOptions) (string, bool, error) {
	if strings.TrimSpace(opts.apiURL) != "" {
		parsed, err := validateUpdateURL(opts.apiURL, true)
		if err != nil {
			return "", false, err
		}
		return parsed.String(), parsed.Scheme == "http", nil
	}
	repo := strings.TrimSpace(opts.repo)
	parts := strings.Split(repo, "/")
	if len(parts) != 2 || parts[0] == "" || parts[1] == "" {
		return "", false, fmt.Errorf("invalid GitHub repository %q", repo)
	}
	return fmt.Sprintf("https://api.github.com/repos/%s/%s/releases/latest", parts[0], parts[1]), false, nil
}

func fetchLatestRelease(ctx context.Context, opts updateOptions, token string) (githubRelease, bool, error) {
	endpoint, allowLoopback, err := releaseAPIURL(opts)
	if err != nil {
		return githubRelease{}, false, err
	}
	client := newUpdateHTTPClient(allowLoopback, 20*time.Second)
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, endpoint, nil)
	if err != nil {
		return githubRelease{}, allowLoopback, err
	}
	req.Header.Set("Accept", "application/vnd.github+json")
	req.Header.Set("User-Agent", "ForwardIt/"+appVersion)
	req.Header.Set("X-GitHub-Api-Version", "2022-11-28")
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := client.Do(req)
	if err != nil {
		return githubRelease{}, allowLoopback, fmt.Errorf("check for updates: %w", err)
	}
	defer drainAndClose(resp.Body)
	if resp.StatusCode == http.StatusNotFound || resp.StatusCode == http.StatusUnauthorized || resp.StatusCode == http.StatusForbidden {
		if token == "" {
			return githubRelease{}, allowLoopback, fmt.Errorf("release metadata unavailable (HTTP %d); if the repository is private, configure FORWARD_IT_GITHUB_TOKEN", resp.StatusCode)
		}
		return githubRelease{}, allowLoopback, fmt.Errorf("release metadata rejected (HTTP %d)", resp.StatusCode)
	}
	if resp.StatusCode != http.StatusOK {
		return githubRelease{}, allowLoopback, fmt.Errorf("GitHub releases API returned HTTP %d", resp.StatusCode)
	}
	var release githubRelease
	if err := json.NewDecoder(io.LimitReader(resp.Body, maxMetadataBytes)).Decode(&release); err != nil {
		return githubRelease{}, allowLoopback, fmt.Errorf("decode release metadata: %w", err)
	}
	if release.Draft || release.Prerelease {
		return githubRelease{}, allowLoopback, errors.New("latest release is a draft or prerelease")
	}
	if _, err := parseSemver(release.TagName); err != nil {
		return githubRelease{}, allowLoopback, err
	}
	return release, allowLoopback, nil
}

func checkForUpdate(ctx context.Context, opts updateOptions) (updateCheckResult, error) {
	component, mode, canAutoApply, err := resolveComponentAndMode(opts.component)
	if err != nil {
		return updateCheckResult{}, err
	}
	token := resolveToken(opts, component)
	release, _, err := fetchLatestRelease(ctx, opts, token)
	if err != nil {
		return updateCheckResult{}, err
	}
	return buildCheckResult(component, mode, canAutoApply, release)
}

func buildCheckResult(component, mode string, canAutoApply bool, release githubRelease) (updateCheckResult, error) {
	current, err := parseSemver(appVersion)
	if err != nil {
		return updateCheckResult{}, err
	}
	latest, err := parseSemver(release.TagName)
	if err != nil {
		return updateCheckResult{}, err
	}
	latestStr := fmt.Sprintf("%d.%d.%d", latest[0], latest[1], latest[2])
	assetName, err := expectedAssetName(component, mode, latestStr)
	if err != nil {
		return updateCheckResult{}, err
	}
	if _, ok := findAsset(release.Assets, assetName); !ok {
		return updateCheckResult{}, fmt.Errorf("release v%s does not contain %s", latestStr, assetName)
	}
	if _, ok := findAsset(release.Assets, checksumsAssetName); !ok {
		return updateCheckResult{}, fmt.Errorf("release v%s does not contain %s", latestStr, checksumsAssetName)
	}
	return updateCheckResult{
		Component:       component,
		InstallMode:     mode,
		CurrentVersion:  appVersion,
		LatestVersion:   latestStr,
		UpdateAvailable: compareSemver(current, latest) < 0,
		CanAutoApply:    canAutoApply,
		Asset:           assetName,
		ReleaseURL:      release.HTMLURL,
		Notes:           strings.TrimSpace(release.Body),
	}, nil
}

func findAsset(assets []githubAsset, name string) (githubAsset, bool) {
	for _, a := range assets {
		if a.Name == name {
			return a, true
		}
	}
	return githubAsset{}, false
}

func downloadAssetToFile(ctx context.Context, asset githubAsset, destPath, token string, allowLoopback bool, maxBytes int64) (string, error) {
	downloadURL := asset.BrowserDownloadURL
	accept := "application/octet-stream"
	if token != "" && strings.TrimSpace(asset.URL) != "" {
		downloadURL = asset.URL
	} else if downloadURL == "" {
		downloadURL = asset.URL
	}
	if _, err := validateUpdateURL(downloadURL, allowLoopback); err != nil {
		return "", err
	}
	client := newUpdateHTTPClient(allowLoopback, 5*time.Minute)
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, downloadURL, nil)
	if err != nil {
		return "", err
	}
	req.Header.Set("Accept", accept)
	req.Header.Set("User-Agent", "ForwardIt/"+appVersion)
	if token != "" {
		req.Header.Set("Authorization", "Bearer "+token)
	}
	resp, err := client.Do(req)
	if err != nil {
		return "", fmt.Errorf("download %s: %w", asset.Name, err)
	}
	defer drainAndClose(resp.Body)
	if resp.StatusCode != http.StatusOK {
		return "", fmt.Errorf("download %s returned HTTP %d", asset.Name, resp.StatusCode)
	}

	tmp, err := os.CreateTemp(filepath.Dir(destPath), ".download-*")
	if err != nil {
		return "", err
	}
	tmpName := tmp.Name()
	defer os.Remove(tmpName)

	hasher := sha256.New()
	limited := io.LimitReader(resp.Body, maxBytes+1)
	written, copyErr := io.Copy(io.MultiWriter(tmp, hasher), limited)
	closeErr := tmp.Close()
	if copyErr != nil {
		return "", fmt.Errorf("write %s: %w", asset.Name, copyErr)
	}
	if closeErr != nil {
		return "", fmt.Errorf("close %s: %w", asset.Name, closeErr)
	}
	if written > maxBytes {
		return "", fmt.Errorf("%s exceeds maximum allowed size (%d bytes)", asset.Name, maxBytes)
	}
	if err := os.Rename(tmpName, destPath); err != nil {
		return "", err
	}
	return hex.EncodeToString(hasher.Sum(nil)), nil
}

func parseSHA256Sums(content []byte) (map[string]string, error) {
	sums := make(map[string]string)
	for line := range strings.SplitSeq(string(content), "\n") {
		line = strings.TrimSpace(line)
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		fields := strings.Fields(line)
		if len(fields) != 2 {
			return nil, fmt.Errorf("invalid SHA256SUMS line %q", line)
		}
		digest := strings.ToLower(fields[0])
		if len(digest) != 64 {
			return nil, fmt.Errorf("invalid SHA-256 digest %q", fields[0])
		}
		if _, err := hex.DecodeString(digest); err != nil {
			return nil, fmt.Errorf("invalid SHA-256 digest %q", fields[0])
		}
		name := strings.TrimPrefix(fields[1], "*")
		name = strings.TrimPrefix(name, "./")
		sums[name] = digest
	}
	if len(sums) == 0 {
		return nil, errors.New("SHA256SUMS contained no entries")
	}
	return sums, nil
}

func downloadVerifiedUpdate(ctx context.Context, opts updateOptions) (updateDownloadResult, error) {
	if !opts.authorized {
		return updateDownloadResult{}, errors.New("update download requires explicit authorization")
	}
	component, mode, canAutoApply, err := resolveComponentAndMode(opts.component)
	if err != nil {
		return updateDownloadResult{}, err
	}
	token := resolveToken(opts, component)
	release, allowLoopback, err := fetchLatestRelease(ctx, opts, token)
	if err != nil {
		return updateDownloadResult{}, err
	}
	check, err := buildCheckResult(component, mode, canAutoApply, release)
	if err != nil {
		return updateDownloadResult{}, err
	}
	if opts.expected != "" && check.LatestVersion != opts.expected {
		return updateDownloadResult{}, errors.New("release changed, check for updates again before installing")
	}
	if !check.UpdateAvailable && !opts.force {
		return updateDownloadResult{updateCheckResult: check}, nil
	}
	fmt.Fprintf(os.Stderr, "Downloading %s for %s (%s), version %s\n", check.Asset, component, mode, check.LatestVersion)

	cacheDir, err := updateCacheDir(opts, component)
	if err != nil {
		return updateDownloadResult{}, err
	}
	stageDir := filepath.Join(cacheDir, "v"+check.LatestVersion)
	if err := os.MkdirAll(stageDir, 0700); err != nil {
		return updateDownloadResult{}, err
	}

	sumsAsset, _ := findAsset(release.Assets, checksumsAssetName)
	sumsPath := filepath.Join(stageDir, checksumsAssetName)
	if _, err := downloadAssetToFile(ctx, sumsAsset, sumsPath, token, allowLoopback, maxMetadataBytes); err != nil {
		return updateDownloadResult{}, err
	}
	sumsBytes, err := os.ReadFile(sumsPath)
	if err != nil {
		return updateDownloadResult{}, err
	}
	sums, err := parseSHA256Sums(sumsBytes)
	if err != nil {
		return updateDownloadResult{}, err
	}
	expectedDigest, ok := sums[check.Asset]
	if !ok {
		return updateDownloadResult{}, fmt.Errorf("%s is missing from SHA256SUMS", check.Asset)
	}

	targetAsset, _ := findAsset(release.Assets, check.Asset)
	artifactPath := filepath.Join(stageDir, check.Asset)
	actualDigest, err := downloadAssetToFile(ctx, targetAsset, artifactPath, token, allowLoopback, maxArtifactBytes)
	if err != nil {
		return updateDownloadResult{}, err
	}
	if subtle.ConstantTimeCompare([]byte(actualDigest), []byte(expectedDigest)) != 1 {
		_ = os.Remove(artifactPath)
		return updateDownloadResult{}, fmt.Errorf("SHA-256 mismatch for %s: expected %s, got %s", check.Asset, expectedDigest, actualDigest)
	}

	return updateDownloadResult{
		updateCheckResult: check,
		ArtifactPath:      artifactPath,
		SHA256:            actualDigest,
	}, nil
}

func extractTarGz(archivePath, destDir string) (string, error) {
	file, err := os.Open(archivePath)
	if err != nil {
		return "", err
	}
	defer file.Close()

	gz, err := gzip.NewReader(file)
	if err != nil {
		return "", fmt.Errorf("open gzip archive: %w", err)
	}
	defer gz.Close()

	tr := tar.NewReader(gz)
	cleanDest := filepath.Clean(destDir)
	var topDir string
	count := 0
	for {
		hdr, err := tr.Next()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			return "", fmt.Errorf("read tar entry: %w", err)
		}
		count++
		if count > maxTarEntries {
			return "", errors.New("archive contains too many files")
		}
		name := filepath.Clean(hdr.Name)
		if name == "." || name == "" {
			continue
		}
		if filepath.IsAbs(name) || strings.HasPrefix(name, "..") || strings.Contains(name, string(filepath.Separator)+"..") {
			return "", fmt.Errorf("unsafe archive path %q", hdr.Name)
		}
		target := filepath.Join(cleanDest, name)
		rel, err := filepath.Rel(cleanDest, target)
		if err != nil || strings.HasPrefix(rel, "..") {
			return "", fmt.Errorf("archive path escapes destination: %q", hdr.Name)
		}
		first := strings.Split(rel, string(filepath.Separator))[0]
		if topDir == "" {
			topDir = first
		} else if topDir != first {
			topDir = "."
		}
		switch hdr.Typeflag {
		case tar.TypeDir:
			if err := os.MkdirAll(target, 0755); err != nil {
				return "", err
			}
		case tar.TypeReg:
			if hdr.Size < 0 || hdr.Size > maxTarEntryBytes {
				return "", fmt.Errorf("archive entry %q exceeds size limit", hdr.Name)
			}
			if err := os.MkdirAll(filepath.Dir(target), 0755); err != nil {
				return "", err
			}
			mode := os.FileMode(hdr.Mode) & 0755
			if mode == 0 {
				mode = 0644
			}
			out, err := os.OpenFile(target, os.O_CREATE|os.O_WRONLY|os.O_TRUNC, mode)
			if err != nil {
				return "", err
			}
			n, copyErr := io.Copy(out, io.LimitReader(tr, maxTarEntryBytes+1))
			closeErr := out.Close()
			if copyErr != nil || closeErr != nil {
				return "", errors.Join(copyErr, closeErr)
			}
			if n > maxTarEntryBytes {
				return "", fmt.Errorf("archive entry %q exceeds size limit", hdr.Name)
			}
		default:
			return "", fmt.Errorf("unsupported archive entry type for %q", hdr.Name)
		}
	}
	if topDir == "" || topDir == "." {
		return cleanDest, nil
	}
	return filepath.Join(cleanDest, topDir), nil
}

func applyUpdate(ctx context.Context, opts updateOptions) error {
	if !opts.authorized {
		return errors.New("update installation requires explicit authorization")
	}
	component, mode, canAutoApply, err := resolveComponentAndMode(opts.component)
	if err != nil {
		return err
	}

	var artifactPath string
	var version string
	if strings.TrimSpace(opts.artifact) != "" {
		if component != "desktop" {
			return errors.New("only desktop updates accept external artifacts")
		}
		artifactPath = opts.artifact
		version = filepath.Base(filepath.Dir(artifactPath))
	} else {
		dl, err := downloadVerifiedUpdate(ctx, opts)
		if err != nil {
			return err
		}
		if !dl.UpdateAvailable && !opts.force {
			return printUpdateOutput(opts.jsonOut, dl, func() {
				fmt.Printf("Forward It %s (%s) is already up to date (%s).\n",
					dl.Component, dl.InstallMode, dl.CurrentVersion)
			})
		}
		if !canAutoApply {
			return fmt.Errorf("update v%s verified at %s; run with elevated privileges to install %s",
				dl.LatestVersion, dl.ArtifactPath, mode)
		}
		artifactPath = dl.ArtifactPath
		opts.digest = dl.SHA256
		version = dl.LatestVersion
	}

	fmt.Fprintf(os.Stderr, "Installing version %s for %s (%s)\n", version, component, mode)
	if opts.waitPID > 0 {
		waitForProcessExit(ctx, opts.waitPID, 25*time.Second)
	}

	name, err := expectedAssetName(component, mode, version)
	if err != nil {
		return err
	}
	if filepath.Base(artifactPath) != name {
		return fmt.Errorf("unexpected update artifact %q, expected %s", artifactPath, name)
	}
	base := ""
	if isElevated() {
		base, err = rootUpdateDir()
		if err != nil {
			return err
		}
	}
	stage, err := os.MkdirTemp(base, "forward-it-apply-*")
	if err != nil {
		return err
	}
	defer os.RemoveAll(stage)
	privatePath := filepath.Join(stage, name)
	if err := copyVerifiedUpdate(artifactPath, privatePath, opts.digest); err != nil {
		return err
	}
	if err := platformApplyUpdate(ctx, component, mode, privatePath, opts); err != nil {
		return err
	}

	if opts.jsonOut {
		return printUpdateOutput(true, map[string]any{
			"updated":   true,
			"component": component,
			"mode":      mode,
			"version":   version,
		}, func() {})
	}
	fmt.Printf("Updated Forward It %s (%s) to %s.\n", component, mode, version)
	return nil
}

func copyVerifiedUpdate(src, dest, digest string) error {
	expected, err := hex.DecodeString(digest)
	if err != nil || len(expected) != sha256.Size {
		return errors.New("missing or invalid update SHA-256 from SHA256SUMS")
	}
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer in.Close()
	out, err := os.OpenFile(dest, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if err != nil {
		return err
	}
	h := sha256.New()
	n, err := io.Copy(io.MultiWriter(out, h), io.LimitReader(in, maxArtifactBytes+1))
	closeErr := out.Close()
	if err != nil {
		return err
	}
	if closeErr != nil {
		return closeErr
	}
	if n > maxArtifactBytes || subtle.ConstantTimeCompare(h.Sum(nil), expected) != 1 {
		return fmt.Errorf("update SHA-256 mismatch at apply time for %s", filepath.Base(src))
	}
	return nil
}
