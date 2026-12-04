package main

import (
	"context"
	"crypto/subtle"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"sync"
	"time"

	"github.com/coreos/go-oidc/v3/oidc"
	"golang.org/x/oauth2"
)

const callbackHost = "127.0.0.1:48734"

type clerkConfig struct {
	DiscoveryURL string `json:"discoveryUrl"`
	ClientID     string `json:"clientId"`
}

type clerkOwner struct {
	clerkConfig
	Subject string `json:"subject"`
}

type enrollment struct {
	clerkConfig
	IDToken string `json:"idToken"`
}

type clerkMetadata struct {
	Issuer        string `json:"issuer"`
	Authorization string `json:"authorization_endpoint"`
	Token         string `json:"token_endpoint"`
	JWKS          string `json:"jwks_uri"`
}

var clerkHTTP = &http.Client{
	Timeout:       7 * time.Second,
	CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
}

func secureURL(raw string) (*url.URL, error) {
	endpoint, err := url.Parse(raw)
	if err != nil || endpoint.Scheme != "https" || endpoint.Hostname() == "" || endpoint.User != nil || endpoint.Fragment != "" {
		return nil, errors.New("Clerk configuration requires HTTPS endpoints")
	}
	return endpoint, nil
}

func clerkProvider(ctx context.Context, cfg clerkConfig, client *http.Client) (*oidc.IDTokenVerifier, *oauth2.Config, error) {
	discovery, err := secureURL(cfg.DiscoveryURL)
	if err != nil || cfg.ClientID == "" {
		return nil, nil, errors.New("enter a Clerk HTTPS discovery URL and public OAuth client ID")
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, discovery.String(), nil)
	if err != nil {
		return nil, nil, err
	}
	resp, err := client.Do(req)
	if err != nil {
		return nil, nil, fmt.Errorf("reach Clerk discovery: %w", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil, nil, fmt.Errorf("Clerk discovery returned HTTP %d", resp.StatusCode)
	}
	var metadata clerkMetadata
	if err := json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&metadata); err != nil {
		return nil, nil, fmt.Errorf("read Clerk discovery: %w", err)
	}
	for _, value := range []string{metadata.Issuer, metadata.Authorization, metadata.Token, metadata.JWKS} {
		endpoint, err := secureURL(value)
		if err != nil || endpoint.Host != discovery.Host {
			return nil, nil, errors.New("Clerk discovery endpoints must share the discovery HTTPS origin")
		}
	}
	rootContext := oidc.ClientContext(context.Background(), client)
	verifier := oidc.NewVerifier(metadata.Issuer, oidc.NewRemoteKeySet(rootContext, metadata.JWKS), &oidc.Config{
		ClientID:             cfg.ClientID,
		SupportedSigningAlgs: []string{oidc.RS256},
	})
	config := &oauth2.Config{
		ClientID:    cfg.ClientID,
		RedirectURL: "http://" + callbackHost + "/callback",
		Scopes:      []string{"openid"},
		Endpoint: oauth2.Endpoint{
			AuthURL:   metadata.Authorization,
			TokenURL:  metadata.Token,
			AuthStyle: oauth2.AuthStyleInParams,
		},
	}
	return verifier, config, nil
}

func verifiedOwner(ctx context.Context, input io.Reader) (*clerkOwner, error) {
	var enroll enrollment
	if err := decodeJSON(io.LimitReader(input, 64<<10), &enroll); err != nil {
		return nil, fmt.Errorf("read Clerk enrollment: %w", err)
	}
	verifier, _, err := clerkProvider(ctx, enroll.clerkConfig, clerkHTTP)
	if err != nil {
		return nil, err
	}
	id, err := verifier.Verify(ctx, enroll.IDToken)
	if err != nil || id.Subject == "" {
		return nil, errors.New("Clerk could not verify your sign-in")
	}
	return &clerkOwner{enroll.clerkConfig, id.Subject}, nil
}

type clerkAccess struct {
	mu       sync.Mutex
	verifier *oidc.IDTokenVerifier
}

func (c *clerkAccess) verify(ctx context.Context, cfg *clerkOwner, raw string) error {
	if cfg == nil || raw == "" {
		return errors.New("Sign in with Clerk to manage this agent.")
	}
	c.mu.Lock()
	if c.verifier == nil {
		verifier, _, err := clerkProvider(ctx, cfg.clerkConfig, clerkHTTP)
		if err != nil {
			c.mu.Unlock()
			return err
		}
		c.verifier = verifier
	}
	verifier := c.verifier
	c.mu.Unlock()
	id, err := verifier.Verify(ctx, raw)
	if err != nil {
		return errors.New("Clerk sign-in expired or could not be verified.")
	}
	if id.Subject != cfg.Subject {
		return errors.New("Sign in with the Clerk account that paired this agent.")
	}
	return nil
}

func loginClerk(ctx context.Context, cfg clerkConfig, output io.Writer) error {
	verifier, oauth, err := clerkProvider(ctx, cfg, clerkHTTP)
	if err != nil {
		return err
	}
	listener, err := net.Listen("tcp4", callbackHost)
	if err != nil {
		return fmt.Errorf("open Clerk sign-in callback: %w", err)
	}
	defer listener.Close()
	state, nonce, pkce := oauth2.GenerateVerifier(), oauth2.GenerateVerifier(), oauth2.GenerateVerifier()
	type callback struct{ code, problem string }
	result := make(chan callback, 1)
	server := &http.Server{
		ReadHeaderTimeout: 3 * time.Second,
		WriteTimeout:      5 * time.Second,
		MaxHeaderBytes:    8 << 10,
		Handler: http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			query := r.URL.Query()
			if r.Method != http.MethodGet || r.Host != callbackHost || r.URL.Path != "/callback" ||
				subtle.ConstantTimeCompare([]byte(query.Get("state")), []byte(state)) != 1 {
				http.Error(w, "Invalid sign-in callback.", http.StatusBadRequest)
				return
			}
			data := callback{code: query.Get("code"), problem: query.Get("error")}
			w.Header().Set("Cache-Control", "no-store")
			w.Header().Set("Referrer-Policy", "no-referrer")
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			fmt.Fprintln(w, `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="dark">
<title>Return to Forward It</title>
<style>
html { color-scheme: dark; background: #111418; color: #d8dce0; font: 1rem/1.5 system-ui, sans-serif }
main { max-width: 34rem; margin: 12vh auto; padding: 0 1.25rem }
</style>
<main><h1>You can return to Forward It now.</h1></main>
</html>`)
			select {
			case result <- data:
			default:
			}
		}),
	}
	go server.Serve(listener)
	defer server.Close()
	encoder := json.NewEncoder(output)
	if err := encoder.Encode(map[string]string{"url": oauth.AuthCodeURL(state, oidc.Nonce(nonce), oauth2.S256ChallengeOption(pkce))}); err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(ctx, 3*time.Minute)
	defer cancel()
	select {
	case data := <-result:
		if data.problem != "" || data.code == "" {
			return errors.New("Clerk sign-in was canceled or declined")
		}
		ctx = context.WithValue(ctx, oauth2.HTTPClient, clerkHTTP)
		token, err := oauth.Exchange(ctx, data.code, oauth2.VerifierOption(pkce))
		if err != nil {
			return errors.New("Clerk could not exchange this sign-in code")
		}
		raw, _ := token.Extra("id_token").(string)
		identity, err := verifier.Verify(ctx, raw)
		if err != nil || identity.Subject == "" || identity.Nonce != nonce {
			return errors.New("Clerk returned an invalid desktop identity")
		}
		return encoder.Encode(map[string]string{"idToken": raw, "subject": identity.Subject})
	case <-ctx.Done():
		return errors.New("Clerk sign-in timed out")
	}
}
