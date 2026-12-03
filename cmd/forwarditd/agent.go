package main

import (
	"context"
	"crypto/subtle"
	"embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"mime"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strconv"
	"sync"
	"time"
)

//go:embed ui/*
var ui embed.FS

type agent struct {
	settings agentSettings
	path     string
	admin    string
	password string
	uiHost   string
	client   *http.Client

	mu      sync.Mutex
	rules   []forward
	pending bool
}

type ruleStatus struct {
	forward
	Endpoint string `json:"endpoint"`
	Status   string `json:"status"`
	Error    string `json:"error,omitempty"`
}

type agentStatus struct {
	Relay   string       `json:"relay"`
	Ports   portRange    `json:"ports"`
	Pending bool         `json:"pending"`
	Rules   []ruleStatus `json:"rules"`
}

type engineStatus struct {
	Name   string `json:"name"`
	Status string `json:"status"`
	Error  string `json:"err"`
}

func runAgent(ctx context.Context, dir string) error {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	var settings agentSettings
	if err := readJSON(filepath.Join(dir, agentFile), &settings); err != nil {
		return err
	}
	if err := settings.validate(); err != nil {
		return err
	}
	path := filepath.Join(dir, forwardsFile)
	var config forwardConfig
	if err := readJSON(path, &config); err != nil {
		return err
	}
	if err := validateRules(config.Proxies, settings.Relay.Ports); err != nil {
		return err
	}
	host := net.JoinHostPort("127.0.0.1", strconv.Itoa(settings.UIPort))
	local, err := net.Listen("tcp4", host)
	if err != nil {
		return fmt.Errorf("start local UI: %w", err)
	}
	defer local.Close()

	adminPort, err := freeAdminPort()
	if err != nil {
		return err
	}
	password, err := randomCredential()
	if err != nil {
		return err
	}
	if err := writeAgentEngine(dir, settings, adminPort, password); err != nil {
		return err
	}
	engineDone, err := startEngine(ctx, "frpc", dir, engineFile)
	if err != nil {
		return err
	}

	a := &agent{
		settings: settings,
		path:     path,
		rules:    config.Proxies,
		admin:    fmt.Sprintf("http://127.0.0.1:%d", adminPort),
		password: password,
		uiHost:   host,
		client: &http.Client{
			Timeout:   2 * time.Second,
			Transport: &http.Transport{DisableKeepAlives: true},
			CheckRedirect: func(*http.Request, []*http.Request) error {
				return http.ErrUseLastResponse
			},
		},
	}
	server := &http.Server{
		Handler:           a.handler(),
		ReadHeaderTimeout: 3 * time.Second,
		ReadTimeout:       5 * time.Second,
		WriteTimeout:      10 * time.Second,
		IdleTimeout:       30 * time.Second,
		MaxHeaderBytes:    8 << 10,
	}
	fmt.Printf("Local UI: http://%s\n", host)
	serverDone := make(chan error, 1)
	go func() { serverDone <- server.Serve(local) }()
	go a.retryReload(ctx)

	select {
	case err := <-engineDone:
		_ = server.Close()
		return err
	case err := <-serverDone:
		cancel()
		<-engineDone
		return err
	case <-ctx.Done():
		_ = server.Close()
		return <-engineDone
	}
}

func freeAdminPort() (int, error) {
	listener, err := net.Listen("tcp4", "127.0.0.1:0")
	if err != nil {
		return 0, err
	}
	defer listener.Close()
	return listener.Addr().(*net.TCPAddr).Port, nil
}

func writeAgentEngine(dir string, settings agentSettings, adminPort int, password string) error {
	p := settings.Relay
	config := map[string]any{
		"serverAddr":    p.Host,
		"serverPort":    p.TunnelPort,
		"loginFailExit": false,
		"includes":      []string{forwardsFile},
		"auth":          p.auth(),
		"transport": map[string]any{
			"tls": map[string]any{"enable": true, "trustedCaFile": certFile, "serverName": p.Host},
		},
		"webServer": map[string]any{"addr": "127.0.0.1", "port": adminPort, "user": uiUser, "password": password},
	}
	return writeJSON(filepath.Join(dir, engineFile), config)
}

func (a *agent) engineRequest(ctx context.Context, path string, result any) error {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, a.admin+path, nil)
	if err != nil {
		return err
	}
	req.SetBasicAuth(uiUser, a.password)
	res, err := a.client.Do(req)
	if err != nil {
		return err
	}
	defer drainAndClose(res.Body)
	if res.StatusCode != http.StatusOK {
		return fmt.Errorf("tunnel engine returned HTTP %d", res.StatusCode)
	}
	if result == nil {
		return nil
	}
	return json.NewDecoder(io.LimitReader(res.Body, 4<<20)).Decode(result)
}

func (a *agent) reload(ctx context.Context) {
	if err := a.engineRequest(ctx, "/api/reload?strictConfig=true", nil); err != nil {
		if !a.pending {
			log.Printf("Forwarding rules saved and awaiting tunnel engine reload: %v", err)
		}
		a.pending = true
		return
	}
	a.pending = false
}

func (a *agent) retryReload(ctx context.Context) {
	ticker := time.NewTicker(2 * time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			a.mu.Lock()
			if a.pending {
				a.reload(ctx)
			}
			a.mu.Unlock()
		}
	}
}

func validateRules(rules []forward, ports portRange) error {
	names := make(map[string]bool, len(rules))
	bindings := make(map[string]bool, len(rules))
	for _, rule := range rules {
		if err := rule.validate(ports); err != nil {
			return fmt.Errorf("forward %q: %w", rule.Name, err)
		}
		if names[rule.Name] {
			return fmt.Errorf("forward %q already exists", rule.Name)
		}
		binding := rule.Type + "/" + strconv.Itoa(rule.RemotePort)
		if bindings[binding] {
			return fmt.Errorf("public port %d is already used for %s", rule.RemotePort, rule.Type)
		}
		names[rule.Name], bindings[binding] = true, true
	}
	return nil
}

func (a *agent) handler() http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /{$}", asset("index.html", "text/html; charset=utf-8"))
	mux.HandleFunc("GET /app.css", asset("app.css", "text/css; charset=utf-8"))
	mux.HandleFunc("GET /app.js", asset("app.js", "text/javascript; charset=utf-8"))
	mux.HandleFunc("GET /api/status", a.status)
	mux.HandleFunc("POST /api/forwards", a.add)
	mux.HandleFunc("DELETE /api/forwards/{name}", a.remove)

	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		w.Header().Set("Content-Security-Policy", "default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'")
		w.Header().Set("X-Content-Type-Options", "nosniff")
		w.Header().Set("Referrer-Policy", "no-referrer")
		if r.Host != a.uiHost || (r.Header.Get("Origin") != "" && r.Header.Get("Origin") != "http://"+a.uiHost) {
			http.Error(w, "Invalid origin", http.StatusForbidden)
			return
		}
		user, password, ok := r.BasicAuth()
		if !ok || user != uiUser || subtle.ConstantTimeCompare([]byte(password), []byte(a.settings.Password)) != 1 {
			w.Header().Set("WWW-Authenticate", `Basic realm="Forward It", charset="UTF-8"`)
			http.Error(w, "Authentication required", http.StatusUnauthorized)
			return
		}
		if r.Method != http.MethodGet && r.Method != http.MethodHead && r.Header.Get("X-Forward-It") != "1" {
			http.Error(w, "Missing Forward It request header", http.StatusForbidden)
			return
		}
		mux.ServeHTTP(w, r)
	})
}

func asset(name, contentType string) http.HandlerFunc {
	return func(w http.ResponseWriter, _ *http.Request) {
		data, err := ui.ReadFile("ui/" + name)
		if err != nil {
			http.Error(w, "Asset not found", http.StatusNotFound)
			return
		}
		w.Header().Set("Content-Type", contentType)
		_, _ = w.Write(data)
	}
}

func (a *agent) status(w http.ResponseWriter, r *http.Request) {
	a.mu.Lock()
	defer a.mu.Unlock()
	p := a.settings.Relay
	result := agentStatus{Relay: p.endpoint(p.TunnelPort), Ports: p.Ports, Pending: a.pending, Rules: make([]ruleStatus, 0, len(a.rules))}
	byName := make(map[string]engineStatus, len(a.rules))
	if len(a.rules) > 0 {
		var engine map[string][]engineStatus
		if err := a.engineRequest(r.Context(), "/api/status", &engine); err == nil {
			for _, group := range engine {
				for _, rule := range group {
					byName[rule.Name] = rule
				}
			}
		}
	}
	for _, rule := range a.rules {
		status := byName[rule.Name]
		state := status.Status
		if state == "" {
			state = "waiting for relay"
		}
		result.Rules = append(result.Rules, ruleStatus{rule, p.endpoint(rule.RemotePort), state, status.Error})
	}
	respondJSON(w, http.StatusOK, result)
}

func (a *agent) add(w http.ResponseWriter, r *http.Request) {
	contentType, _, err := mime.ParseMediaType(r.Header.Get("Content-Type"))
	if err != nil || contentType != "application/json" {
		respondError(w, http.StatusUnsupportedMediaType, errors.New("expected application/json"))
		return
	}
	var rule forward
	if err := decodeJSON(http.MaxBytesReader(w, r.Body, 2048), &rule); err != nil {
		respondError(w, http.StatusBadRequest, err)
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()

	rules := make([]forward, 0, len(a.rules)+1)
	rules = append(rules, a.rules...)
	rules = append(rules, rule)
	if err := validateRules(rules, a.settings.Relay.Ports); err != nil {
		respondError(w, http.StatusBadRequest, err)
		return
	}
	a.save(w, r, rules, http.StatusCreated)
}

func (a *agent) remove(w http.ResponseWriter, r *http.Request) {
	a.mu.Lock()
	defer a.mu.Unlock()
	rules := make([]forward, 0, len(a.rules))
	name := r.PathValue("name")
	for _, rule := range a.rules {
		if rule.Name != name {
			rules = append(rules, rule)
		}
	}
	if len(rules) == len(a.rules) {
		respondError(w, http.StatusNotFound, fmt.Errorf("forward %q does not exist", name))
		return
	}
	a.save(w, r, rules, http.StatusOK)
}

func (a *agent) save(w http.ResponseWriter, r *http.Request, rules []forward, code int) {
	if err := writeJSON(a.path, forwardConfig{Proxies: rules}); err != nil {
		log.Printf("Save forwarding rules: %v", err)
		respondError(w, http.StatusInternalServerError, errors.New("could not save forwarding rules"))
		return
	}
	a.rules = rules
	a.reload(r.Context())
	respondJSON(w, code, map[string]bool{"pending": a.pending})
}

func respondError(w http.ResponseWriter, code int, err error) {
	respondJSON(w, code, map[string]string{"error": err.Error()})
}

func respondJSON(w http.ResponseWriter, code int, data any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(code)
	if err := json.NewEncoder(w).Encode(data); err != nil && !errors.Is(err, os.ErrClosed) {
		log.Printf("Write management response: %v", err)
	}
}
