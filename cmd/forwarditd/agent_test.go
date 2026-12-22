package main

import (
	"crypto/ed25519"
	"crypto/mldsa"
	"crypto/tls"
	"crypto/x509"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestEditAndPauseForwardKeepsConfigurationConsistent(t *testing.T) {
	engine := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/api/reload":
			w.WriteHeader(http.StatusOK)
		case "/api/status":
			_, _ = w.Write([]byte(`{"tcp":[{"name":"other","status":"running"}]}`))
		default:
			t.Errorf("unexpected engine request %s", r.URL)
			w.WriteHeader(http.StatusNotFound)
		}
	}))
	defer engine.Close()
	a := &agent{
		settings: agentSettings{Relay: pairing{Host: "relay.example.com", TunnelPort: 7000, Ports: portRange{20000, 20100}}},
		path:     filepath.Join(t.TempDir(), forwardsFile), admin: engine.URL, client: engine.Client(), started: time.Now(),
		rules: []forward{
			{Name: "game", Type: "tcp", LocalIP: "127.0.0.1", LocalPort: 25565, RemotePort: 20000},
			{Name: "other", Type: "tcp", LocalIP: "127.0.0.1", LocalPort: 80, RemotePort: 20001},
		},
	}
	request := func(handler http.HandlerFunc, method, name, body string, want int) *httptest.ResponseRecorder {
		t.Helper()
		r := httptest.NewRequest(method, "/api/forwards", strings.NewReader(body))
		r.SetPathValue("name", name)
		r.Header.Set("Content-Type", "application/json")
		w := httptest.NewRecorder()
		handler(w, r)
		if w.Code != want {
			t.Fatalf("%s %s = %d (%s), want %d", method, name, w.Code, w.Body, want)
		}
		return w
	}
	if !a.rules[0].enabled() {
		t.Fatal("legacy forwards should be enabled")
	}
	request(a.setEnabled, http.MethodPatch, "game", `{"enabled":false}`, http.StatusOK)
	request(a.edit, http.MethodPut, "game", `{"name":"game2","type":"tcp","localIP":"127.0.0.1","localPort":3000,"remotePort":20001}`, http.StatusBadRequest)
	if a.rules[0].Name != "game" || a.rules[0].enabled() {
		t.Fatal("a rejected edit changed a saved forward")
	}
	request(a.edit, http.MethodPut, "game", `{"name":"game2","type":"udp","localIP":"::1","localPort":19132,"remotePort":20001}`, http.StatusOK)
	var stored forwardConfig
	if err := readJSON(a.path, &stored); err != nil {
		t.Fatal(err)
	}
	if rule := stored.Proxies[0]; rule.enabled() || rule.Name != "game2" || rule.LocalPort != 19132 || rule.Type != "udp" {
		t.Fatalf("edit did not persist the updated paused forward: %+v", rule)
	}
	response := request(a.status, http.MethodGet, "", "", http.StatusOK)
	var status agentStatus
	if err := json.Unmarshal(response.Body.Bytes(), &status); err != nil {
		t.Fatal(err)
	}
	if !status.EngineReady || status.Pending || status.Rules[0].Status != "paused" || status.Rules[1].Status != "running" {
		t.Fatalf("incorrect service status: %+v", status)
	}
	request(a.setEnabled, http.MethodPatch, "game2", `{"enabled":true}`, http.StatusOK)
	if !a.rules[0].enabled() {
		t.Fatal("resume did not enable the forward")
	}
}

func TestLocalManagementAuthentication(t *testing.T) {
	engine := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		_, _ = w.Write([]byte("{}"))
	}))
	defer engine.Close()
	a := &agent{
		control:  controlInfo{Address: "127.0.0.1:41234", Token: strings.Repeat("a", 64)},
		settings: agentSettings{Relay: pairing{Host: "relay.example.com", TunnelPort: 7000, Ports: portRange{20000, 20100}}},
		client:   engine.Client(), admin: engine.URL, started: time.Now(),
	}
	for _, tc := range []struct {
		name, host, token, origin, method string
		want                              int
	}{
		{"private capability", a.control.Address, a.control.Token, "", http.MethodGet, 200},
		{"missing capability", a.control.Address, "", "", http.MethodGet, 401},
		{"wrong capability", a.control.Address, strings.Repeat("b", 64), "", http.MethodGet, 401},
		{"browser origin", a.control.Address, a.control.Token, "https://malicious.invalid", http.MethodGet, 403},
		{"DNS rebinding", "attacker.invalid", a.control.Token, "", http.MethodGet, 403},
		{"write without custom header", a.control.Address, a.control.Token, "", http.MethodPost, 403},
	} {
		t.Run(tc.name, func(t *testing.T) {
			request := httptest.NewRequest(tc.method, "/api/status", nil)
			request.Host = tc.host
			request.Header.Set("X-Forward-It-Token", tc.token)
			request.Header.Set("Origin", tc.origin)
			response := httptest.NewRecorder()
			a.handler().ServeHTTP(response, request)
			if response.Code != tc.want {
				t.Fatalf("status=%d body=%s", response.Code, response.Body)
			}
		})
	}
}

func TestRelayCertificateUsesMLDSA65(t *testing.T) {
	certPEM, keyPEM, err := newCertificate("relay.example.com")
	if err != nil {
		t.Fatal(err)
	}
	cert, err := tls.X509KeyPair(certPEM, keyPEM)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok := cert.PrivateKey.(*mldsa.PrivateKey); !ok {
		t.Fatal("relay private key is not ML-DSA")
	}
	if cert.Leaf.SignatureAlgorithm != x509.MLDSA65 {
		t.Fatalf("certificate signature: %v", cert.Leaf.SignatureAlgorithm)
	}
	p := pairing{Host: "relay.example.com", TunnelPort: 7000, Ports: portRange{20000, 20100}, Token: strings.Repeat("a", 64), Certificate: string(certPEM)}
	if err := p.validate(); err != nil {
		t.Fatal(err)
	}
}

func TestPairingUpdatePreservesForwards(t *testing.T) {
	root := t.TempDir()
	relay, agentDir := filepath.Join(root, "relay"), filepath.Join(root, "agent")
	if err := initRelay(relay, "127.0.0.1", "::", 7000, "20000-20100"); err != nil {
		t.Fatal(err)
	}
	file := filepath.Join(relay, pairingFile)
	if err := initAgent(agentDir, file); err != nil {
		t.Fatal(err)
	}
	disabled := false
	original := forwardConfig{Proxies: []forward{{Name: "kept", Type: "tcp", LocalIP: "127.0.0.1", LocalPort: 22, RemotePort: 20000, Enabled: &disabled}}}
	if err := writeJSON(filepath.Join(agentDir, forwardsFile), original); err != nil {
		t.Fatal(err)
	}
	if err := initAgent(agentDir, file); err != nil {
		t.Fatal(err)
	}
	var saved forwardConfig
	if err := readJSON(filepath.Join(agentDir, forwardsFile), &saved); err != nil {
		t.Fatal(err)
	}
	if len(saved.Proxies) != 1 || saved.Proxies[0].enabled() || saved.Proxies[0].Name != "kept" {
		t.Fatalf("forwards changed: %+v", saved)
	}
	var config pairing
	if err := readJSON(file, &config); err != nil {
		t.Fatal(err)
	}
	config.Ports = portRange{30000, 30100}
	if err := writeJSON(file, config); err != nil {
		t.Fatal(err)
	}
	if err := initAgent(agentDir, file); err == nil {
		t.Fatal("incompatible relay range accepted")
	}
	var active agentSettings
	if err := readJSON(filepath.Join(agentDir, agentFile), &active); err != nil {
		t.Fatal(err)
	}
	if active.Relay.Ports.Start != 20000 {
		t.Fatal("failed update changed relay settings")
	}
}

func TestPairingRejectsClassicalRelay(t *testing.T) {
	pub, key, err := ed25519.GenerateKey(nil)
	if err != nil {
		t.Fatal(err)
	}
	p := pairing{Host: "relay.example.com", TunnelPort: 7000, Ports: portRange{20000, 20100}, Token: strings.Repeat("a", 64)}
	cert, certKey, err := certificateForKey(p.Host, pub, key)
	if err != nil {
		t.Fatal(err)
	}
	p.Certificate = string(cert)
	if err := p.validate(); err == nil || !strings.Contains(err.Error(), "re-pair") {
		t.Fatalf("expected re-pair guidance, got %v", err)
	}
	if err := requireDualStack(); err != nil {
		t.Skipf("relay validation requires dual-stack sockets: %v", err)
	}
	dir := filepath.Join(t.TempDir(), "relay")
	if err := initRelay(dir, p.Host, "::", p.TunnelPort, "20000-20100"); err != nil {
		t.Fatal(err)
	}
	if err := checkRelay(dir); err != nil {
		t.Fatalf("generated relay configuration was rejected: %v", err)
	}
	if err := os.WriteFile(filepath.Join(dir, certFile), cert, 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, keyFile), certKey, 0600); err != nil {
		t.Fatal(err)
	}
	if err := checkRelay(dir); err == nil || !strings.Contains(err.Error(), "re-pair") {
		t.Fatalf("expected relay validation to reject the classical key, got %v", err)
	}
}

func TestControlTLS(t *testing.T) {
	pem, key, err := newCertificate("127.0.0.1")
	if err != nil {
		t.Fatal(err)
	}
	cert, err := tls.X509KeyPair(pem, key)
	if err != nil {
		t.Fatal(err)
	}
	s := httptest.NewUnstartedServer(http.NotFoundHandler())
	s.TLS = controlServerTLS(cert)
	s.StartTLS()
	defer s.Close()
	roots := x509.NewCertPool()
	roots.AddCert(cert.Leaf)
	config := controlClientTLS(roots)
	conn, err := tls.Dial("tcp", s.Listener.Addr().String(), config)
	if err != nil {
		t.Fatal(err)
	}
	defer conn.Close()
	state := conn.ConnectionState()
	if state.Version != tls.VersionTLS13 || state.CurveID != tls.MLKEM1024 || state.PeerCertificates[0].SignatureAlgorithm != x509.MLDSA65 {
		t.Fatal("expected TLS 1.3 with ML-KEM-1024 and ML-DSA-65")
	}
	for _, version := range []uint16{tls.VersionTLS12, tls.VersionTLS13} {
		classical := config.Clone()
		classical.MinVersion, classical.MaxVersion = version, version
		classical.CurvePreferences = []tls.CurveID{tls.X25519}
		if c, err := tls.Dial("tcp", s.Listener.Addr().String(), classical); err == nil {
			c.Close()
			t.Errorf("accepted classical client with %s", tls.VersionName(version))
		}
	}
}
