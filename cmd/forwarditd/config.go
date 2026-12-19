package main

import (
	"crypto"
	"crypto/mldsa"
	"crypto/rand"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/hex"
	"encoding/json"
	"encoding/pem"
	"errors"
	"fmt"
	"io"
	"math/big"
	"net"
	"net/netip"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"time"
)

const (
	pairingFile  = "pairing.json"
	agentFile    = "agent.json"
	controlFile  = "control.json"
	forwardsFile = "forwards.json"
	relayFile    = "frps.json"
	engineFile   = "frpc.json"
	certFile     = "relay.pem"
	keyFile      = "relay.key"
	uiUser       = "forward-it"
)

type portRange struct {
	Start int `json:"start"`
	End   int `json:"end"`
}

type pairing struct {
	Host        string    `json:"host"`
	TunnelPort  int       `json:"tunnelPort"`
	Ports       portRange `json:"ports"`
	Token       string    `json:"token"`
	Certificate string    `json:"certificate"`
}

type agentSettings struct {
	Relay          pairing         `json:"relay"`
	LegacyPort     int             `json:"uiPort,omitempty"`
	LegacyPassword string          `json:"password,omitempty"`
	LegacyAccount  json.RawMessage `json:"clerk,omitempty"`
}

type forward struct {
	Annotations map[string]string `json:"annotations,omitempty"`
	Name        string            `json:"name"`
	Type        string            `json:"type"`
	LocalIP     string            `json:"localIP"`
	LocalPort   int               `json:"localPort"`
	RemotePort  int               `json:"remotePort"`
	Enabled     *bool             `json:"enabled,omitempty"`
}

func (r forward) enabled() bool { return r.Enabled == nil || *r.Enabled }

type forwardConfig struct {
	Proxies []forward `json:"proxies"`
}

type engineAuth struct {
	Method           string   `json:"method"`
	Token            string   `json:"token"`
	AdditionalScopes []string `json:"additionalScopes"`
}

func (p pairing) auth() engineAuth {
	return engineAuth{"token", p.Token, []string{"HeartBeats", "NewWorkConns"}}
}

func validPort(port int) bool { return port >= 1 && port <= 65535 }

func validPublicPort(port int) bool { return port >= 1024 && validPort(port) }

var (
	dnsLabel   = regexp.MustCompile(`^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$`)
	ruleName   = regexp.MustCompile(`^[a-zA-Z0-9][a-zA-Z0-9_-]{0,62}$`)
	credential = regexp.MustCompile(`^[0-9a-f]{64}$`)
)

func validHost(host string) bool {
	if ip, err := netip.ParseAddr(host); err == nil {
		return ip.Zone() == "" && !ip.IsUnspecified() && !ip.IsMulticast()
	}
	dnsName := strings.TrimSuffix(host, ".")
	if len(dnsName) > 253 {
		return false
	}
	for label := range strings.SplitSeq(dnsName, ".") {
		if !dnsLabel.MatchString(label) {
			return false
		}
	}
	return true
}

func (p pairing) validateEndpoint() error {
	if !validHost(p.Host) {
		return errors.New("relay host must be a DNS name or IP address without brackets")
	}
	if !validPublicPort(p.TunnelPort) {
		return errors.New("relay tunnel port must be 1024–65535")
	}
	if !validPublicPort(p.Ports.Start) || !validPublicPort(p.Ports.End) || p.Ports.Start > p.Ports.End {
		return errors.New("forwarding range must be within 1024–65535, with the lower port first")
	}
	if p.TunnelPort >= p.Ports.Start && p.TunnelPort <= p.Ports.End {
		return errors.New("forwarding range must exclude the tunnel port")
	}
	return nil
}

func (p pairing) validate() error {
	if err := p.validateEndpoint(); err != nil {
		return err
	}
	if !credential.MatchString(p.Token) {
		return errors.New("invalid relay token")
	}
	block, extra := pem.Decode([]byte(p.Certificate))
	if block == nil || block.Type != "CERTIFICATE" || len(strings.TrimSpace(string(extra))) != 0 {
		return errors.New("pairing must contain one relay certificate")
	}
	cert, err := x509.ParseCertificate(block.Bytes)
	if err != nil {
		return fmt.Errorf("parse relay certificate: %w", err)
	}
	if err := requireRelayCertificate(cert); err != nil {
		return err
	}
	roots := x509.NewCertPool()
	roots.AddCert(cert)
	_, err = cert.Verify(x509.VerifyOptions{DNSName: p.Host, Roots: roots})
	if err != nil {
		return fmt.Errorf("verify relay certificate: %w", err)
	}
	return nil
}

func requireRelayCertificate(cert *x509.Certificate) error {
	key, ok := cert.PublicKey.(*mldsa.PublicKey)
	if !ok || key.Parameters() != mldsa.MLDSA65() || cert.SignatureAlgorithm != x509.MLDSA65 {
		return errors.New("this relay requires an ML-DSA-65 certificate. Re-run relay setup to generate a new certificate and re-pair")
	}
	return nil
}

func (s agentSettings) validate() error {
	return s.Relay.validate()
}

func (r forward) validate(p portRange) error {
	if !ruleName.MatchString(r.Name) {
		return errors.New("name must be 1–63 letters, digits, underscores, or hyphens and start with a letter or digit")
	}
	if r.Type != "tcp" && r.Type != "udp" {
		return errors.New("protocol must be tcp or udp")
	}
	ip, err := netip.ParseAddr(r.LocalIP)
	if err != nil || ip.IsUnspecified() || ip.IsMulticast() {
		return errors.New("local address must be a unicast IP address")
	}
	if !validPort(r.LocalPort) {
		return errors.New("local port must be 1–65535")
	}
	if r.RemotePort < p.Start || r.RemotePort > p.End {
		return fmt.Errorf("public port must be %d–%d", p.Start, p.End)
	}
	return nil
}

func (p pairing) endpoint(port int) string {
	return net.JoinHostPort(p.Host, strconv.Itoa(port))
}

func parsePortRange(value string) (portRange, error) {
	first, last, found := strings.Cut(value, "-")
	if !found {
		last = first
	}
	start, err := strconv.Atoi(first)
	if err != nil {
		return portRange{}, fmt.Errorf("invalid forwarding range %q", value)
	}
	end, err := strconv.Atoi(last)
	if err != nil {
		return portRange{}, fmt.Errorf("invalid forwarding range %q", value)
	}
	return portRange{start, end}, nil
}

func randomCredential() (string, error) {
	data := make([]byte, 32)
	if _, err := rand.Read(data); err != nil {
		return "", err
	}
	return hex.EncodeToString(data), nil
}

func newCertificate(host string) ([]byte, []byte, error) {
	private, err := mldsa.GenerateKey(mldsa.MLDSA65())
	if err != nil {
		return nil, nil, err
	}
	return certificateForKey(host, private.Public(), private)
}

func certificateForKey(host string, public crypto.PublicKey, private crypto.PrivateKey) ([]byte, []byte, error) {
	limit := new(big.Int).Lsh(big.NewInt(1), 128)
	serial, err := rand.Int(rand.Reader, limit)
	if err != nil {
		return nil, nil, err
	}
	now := time.Now()
	template := x509.Certificate{
		SerialNumber: serial.Add(serial, big.NewInt(1)),
		Subject:      pkix.Name{CommonName: "Forward It relay"},
		NotBefore:    now.Add(-5 * time.Minute),
		NotAfter:     now.AddDate(5, 0, 0),
		KeyUsage:     x509.KeyUsageDigitalSignature,
		ExtKeyUsage:  []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
	}
	if ip := net.ParseIP(host); ip != nil {
		template.IPAddresses = []net.IP{ip}
	} else {
		template.DNSNames = []string{strings.TrimSuffix(host, ".")}
	}
	cert, err := x509.CreateCertificate(rand.Reader, &template, &template, public, private)
	if err != nil {
		return nil, nil, err
	}
	key, err := x509.MarshalPKCS8PrivateKey(private)
	if err != nil {
		return nil, nil, err
	}
	return pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: cert}),
		pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: key}), nil
}

func initDirectory(dir string, populate func() error) error {
	if err := os.MkdirAll(filepath.Dir(dir), 0700); err != nil {
		return err
	}
	if err := os.Mkdir(dir, 0700); err != nil {
		return fmt.Errorf("create state directory: %w", err)
	}
	if err := populate(); err != nil {
		return errors.Join(err, os.RemoveAll(dir))
	}
	return nil
}

func decodeJSON(r io.Reader, dest any) error {
	decoder := json.NewDecoder(r)
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(dest); err != nil {
		return err
	}
	var trailing any
	if err := decoder.Decode(&trailing); !errors.Is(err, io.EOF) {
		return errors.New("expected one JSON value")
	}
	return nil
}

func readJSON(path string, dest any) error {
	file, err := os.Open(path)
	if err != nil {
		return err
	}
	defer file.Close()
	if err := decodeJSON(file, dest); err != nil {
		return fmt.Errorf("read %s: %w", path, err)
	}
	return nil
}

func writeJSON(path string, data any) error {
	content, err := json.MarshalIndent(data, "", "  ")
	if err != nil {
		return err
	}
	return writePrivate(path, append(content, '\n'))
}

func writePrivate(path string, data []byte) error {
	temp, err := os.CreateTemp(filepath.Dir(path), ".forward-it-*")
	if err != nil {
		return err
	}
	defer os.Remove(temp.Name())
	_, writeErr := temp.Write(data)
	err = errors.Join(writeErr, temp.Sync(), temp.Close())
	if err != nil {
		return err
	}
	return os.Rename(temp.Name(), path)
}
