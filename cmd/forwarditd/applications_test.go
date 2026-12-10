package main

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestApplicationMappingsAreAtomicAndGrouped(t *testing.T) {
	engine := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(200) }))
	defer engine.Close()
	a := &agent{settings: agentSettings{Relay: pairing{Ports: portRange{20000, 20100}}}, path: filepath.Join(t.TempDir(), forwardsFile), admin: engine.URL, client: engine.Client()}
	request := func(handler http.HandlerFunc, id, body string, expected int) {
		t.Helper()
		r := httptest.NewRequest(http.MethodPost, "/api/applications", strings.NewReader(body))
		r.Header.Set("Content-Type", "application/json")
		r.SetPathValue("id", id)
		w := httptest.NewRecorder()
		handler(w, r)
		if w.Code != expected {
			t.Fatalf("status %d: %s", w.Code, w.Body)
		}
	}
	request(a.saveApplication, "", `{"name":"Game server","ports":[{"type":"tcp","localIP":"127.0.0.1","localPort":7777,"remotePort":20000},{"type":"udp","localIP":"::1","localPort":7778,"remotePort":20000},{"type":"udp","localIP":"::1","localPort":7779,"remotePort":20001}]}`, 200)
	if len(a.rules) != 3 {
		t.Fatal("missing mappings")
	}
	id := a.rules[0].application()
	for _, rule := range a.rules {
		if rule.application() != id || rule.Annotations[applicationName] != "Game server" {
			t.Fatal("group identity lost")
		}
	}
	before, _ := os.ReadFile(a.path)
	invalid := applicationRequest{ID: id, Name: "Changed", Ports: []forward{{Type: "tcp", LocalIP: "127.0.0.1", LocalPort: 22, RemotePort: 20002}, {Type: "tcp", LocalIP: "::1", LocalPort: 80, RemotePort: 20002}}}
	encoded, _ := json.Marshal(invalid)
	request(a.saveApplication, "", string(encoded), 400)
	after, _ := os.ReadFile(a.path)
	if string(before) != string(after) || len(a.rules) != 3 {
		t.Fatal("invalid batch partially changed rules")
	}
	request(a.enableApplication, id, `{"enabled":false}`, 200)
	for _, rule := range a.rules {
		if rule.enabled() {
			t.Fatal("pause did not cover every mapping")
		}
	}
	request(a.enableApplication, id, `{"enabled":true}`, 200)
	for _, rule := range a.rules {
		if !rule.enabled() {
			t.Fatal("resume did not cover every mapping")
		}
	}
	request(a.removeApplication, id, "", 200)
	if len(a.rules) != 0 {
		t.Fatal("removal left mappings behind")
	}
}

func TestRelayRejectsSingleStackConfiguration(t *testing.T) {
	for _, bind := range []string{"0.0.0.0", "127.0.0.1", "::1"} {
		if err := initRelay(filepath.Join(t.TempDir(), "relay"), "relay.example.com", bind, 7000, "20000-20100"); err == nil {
			t.Fatalf("accepted %s", bind)
		}
	}
}
