//go:build forwardit_frp_test

package transport

import (
	"crypto/tls"
	"net"
	"testing"
	"time"
)

func TestForwardItRequiresHybridPQ(t *testing.T) {
	t.Setenv("GODEBUG", "tlsmlkem=0,tlssecpmlkem=0")
	serverConfig, err := NewServerTLSConfig("", "", "")
	if err != nil {
		t.Fatal(err)
	}
	clientConfig, err := NewClientTLSConfig("", "", "", "localhost")
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		name                             string
		classicalClient, classicalServer bool
	}{
		{"hybrid succeeds even when defaults disable ML-KEM", false, false},
		{"classical client rejected", true, false},
		{"classical server rejected", false, true},
	} {
		t.Run(test.name, func(t *testing.T) {
			clientTLS, serverTLS := clientConfig.Clone(), serverConfig.Clone()
			if test.classicalClient {
				clientTLS.CurvePreferences = []tls.CurveID{tls.X25519}
			}
			if test.classicalServer {
				serverTLS.CurvePreferences = []tls.CurveID{tls.X25519}
			}
			left, right := net.Pipe()
			defer left.Close()
			defer right.Close()
			deadline := time.Now().Add(3 * time.Second)
			left.SetDeadline(deadline)
			right.SetDeadline(deadline)
			server, client := tls.Server(left, serverTLS), tls.Client(right, clientTLS)
			done := make(chan error, 1)
			go func() { done <- server.Handshake() }()
			clientErr := client.Handshake()
			serverErr := <-done
			if test.classicalClient || test.classicalServer {
				if clientErr == nil || serverErr == nil {
					t.Fatal("classical peer completed a handshake")
				}
				return
			}
			if clientErr != nil || serverErr != nil {
				t.Fatalf("handshake: client=%v server=%v", clientErr, serverErr)
			}
			for _, conn := range []*tls.Conn{server, client} {
				state := conn.ConnectionState()
				if state.Version != tls.VersionTLS13 || state.CurveID != tls.X25519MLKEM768 {
					t.Fatalf("unexpected TLS state: version=%x curve=%v", state.Version, state.CurveID)
				}
			}
		})
	}
}
