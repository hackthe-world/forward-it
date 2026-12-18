package main

import (
	"bytes"
	"context"
	"crypto/tls"
	"crypto/x509"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/netip"
	"path/filepath"
	"time"
)

func desktopRequest(ctx context.Context, dir, action string, input io.Reader, output io.Writer) error {
	var data struct {
		Application applicationRequest `json:"application"`
		Rule        forward            `json:"rule"`
		Name        string             `json:"name"`
		Enabled     *bool              `json:"enabled"`
	}
	if err := decodeJSON(io.LimitReader(input, 64<<10), &data); err != nil {
		return err
	}
	var control controlInfo
	if err := readJSON(filepath.Join(dir, controlFile), &control); err != nil {
		return errors.New("The Forward It service is stopped or starting.")
	}
	address, err := netip.ParseAddrPort(control.Address)
	if err != nil || !address.Addr().IsLoopback() || !credential.MatchString(control.Token) {
		return errors.New("The Forward It service published an invalid local address.")
	}
	roots := x509.NewCertPool()
	if !roots.AppendCertsFromPEM([]byte(control.Certificate)) {
		return errors.New("The Forward It service published an invalid local certificate.")
	}
	client := &http.Client{
		Timeout: 8 * time.Second,
		Transport: &http.Transport{
			TLSClientConfig: controlClientTLS(roots),
		},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
	method, route := http.MethodGet, "/api/status"
	var body io.Reader
	switch action {
	case "status":
	case "save-application", "enable-application", "remove-application":
		method, route = http.MethodPost, "/api/applications"
		var payload any = data.Application
		if action != "save-application" {
			if !ruleName.MatchString(data.Name) {
				return errors.New("invalid application id")
			}
			route += "/" + data.Name
			method = http.MethodPatch
			payload = map[string]*bool{"enabled": data.Enabled}
			if action == "remove-application" {
				method, payload = http.MethodDelete, nil
			}
		}
		if payload != nil {
			encoded, err := json.Marshal(payload)
			if err != nil {
				return err
			}
			body = bytes.NewReader(encoded)
		}
	case "add", "edit", "enable", "remove":
		method, route = http.MethodPost, "/api/forwards"
		if action != "add" {
			if !ruleName.MatchString(data.Name) {
				return errors.New("invalid forward name")
			}
			route += "/" + data.Name
		}
		var payload any = data.Rule
		switch action {
		case "edit":
			method = http.MethodPut
		case "enable":
			method = http.MethodPatch
			payload = map[string]*bool{"enabled": data.Enabled}
		case "remove":
			method, payload = http.MethodDelete, nil
		}
		if payload == nil {
			break
		}
		encoded, err := json.Marshal(payload)
		if err != nil {
			return err
		}
		body = bytes.NewReader(encoded)
	default:
		return errors.New("invalid desktop request")
	}
	request, err := http.NewRequestWithContext(ctx, method, "https://"+address.String()+route, body)
	if err != nil {
		return err
	}
	request.Header.Set("X-Forward-It-Token", control.Token)
	request.Header.Set("X-Forward-It", "1")
	if body != nil {
		request.Header.Set("Content-Type", "application/json")
	}
	resp, err := client.Do(request)
	if err != nil {
		return errors.New("Could not reach the Forward It service.")
	}
	defer resp.Body.Close()
	reader := io.LimitReader(resp.Body, 4<<20)
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		var msg struct {
			Error string `json:"error"`
		}
		if err := json.NewDecoder(reader).Decode(&msg); err == nil && msg.Error != "" {
			return errors.New(msg.Error)
		}
		return fmt.Errorf("Forward It service returned HTTP %d", resp.StatusCode)
	}
	_, err = io.Copy(output, reader)
	return err
}

func controlClientTLS(roots *x509.CertPool) *tls.Config {
	return &tls.Config{
		MinVersion:       tls.VersionTLS13,
		CurvePreferences: []tls.CurveID{tls.MLKEM1024},
		RootCAs:          roots,
	}
}
