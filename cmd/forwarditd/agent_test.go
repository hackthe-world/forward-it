package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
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
