package main

import (
	"crypto/tls"
	"crypto/x509"
	"errors"
	"fmt"
	"path/filepath"
)

func checkRelay(dir string) error {
	var config struct {
		BindAddr      string      `json:"bindAddr"`
		ProxyBindAddr string      `json:"proxyBindAddr"`
		BindPort      int         `json:"bindPort"`
		AllowPorts    []portRange `json:"allowPorts"`
		Auth          engineAuth  `json:"auth"`
		Transport     struct {
			TLS struct {
				Force    bool   `json:"force"`
				CertFile string `json:"certFile"`
				KeyFile  string `json:"keyFile"`
			} `json:"tls"`
		} `json:"transport"`
	}
	if err := readJSON(filepath.Join(dir, relayFile), &config); err != nil {
		return err
	}
	if !validPublicPort(config.BindPort) || config.Auth.Method != "token" || !credential.MatchString(config.Auth.Token) {
		return errors.New("invalid relay port or authentication")
	}
	if config.BindAddr != "::" || config.ProxyBindAddr != "::" {
		return errors.New("relay tunnel and public TCP/UDP listeners must use :: for IPv4 and IPv6")
	}
	if err := requireDualStack(); err != nil {
		return err
	}
	if len(config.AllowPorts) != 1 {
		return errors.New("expected one relay port range")
	}
	ports := config.AllowPorts[0]
	if err := (pairing{Host: "localhost", TunnelPort: config.BindPort, Ports: ports}).validateEndpoint(); err != nil {
		return err
	}
	if !config.Transport.TLS.Force || config.Transport.TLS.CertFile != certFile || config.Transport.TLS.KeyFile != keyFile {
		return errors.New("relay must require TLS and use relay.pem and relay.key")
	}
	cert, err := tls.LoadX509KeyPair(filepath.Join(dir, certFile), filepath.Join(dir, keyFile))
	if err != nil {
		return fmt.Errorf("load relay certificate and matching private key: %w", err)
	}
	if err := requireRelayCertificate(cert.Leaf); err != nil {
		return err
	}
	roots := x509.NewCertPool()
	roots.AddCert(cert.Leaf)
	if _, err := cert.Leaf.Verify(x509.VerifyOptions{Roots: roots}); err != nil {
		return fmt.Errorf("verify relay certificate: %w", err)
	}
	return nil
}
