package main

import (
	"errors"
	"fmt"
	"net/http"
	"strings"
	"unicode"
	"unicode/utf8"
)

const applicationID = "forward-it/application-id"
const applicationName = "forward-it/application-name"

type applicationRequest struct {
	ID    string    `json:"id"`
	Name  string    `json:"name"`
	Ports []forward `json:"ports"`
}

func (rule forward) application() string {
	if id := rule.Annotations[applicationID]; id != "" {
		return id
	}
	return rule.Name // Old single-port forwards are independent applications.
}

func (a *agent) saveApplication(w http.ResponseWriter, r *http.Request) {
	var app applicationRequest
	if !readForwardRequest(w, r, &app) {
		return
	}
	app.Name = strings.TrimSpace(app.Name)
	if app.Name == "" || utf8.RuneCountInString(app.Name) > 80 || strings.ContainsFunc(app.Name, unicode.IsControl) {
		respondError(w, http.StatusBadRequest, errors.New("application name must contain 1–80 printable characters"))
		return
	}
	if len(app.Ports) == 0 || len(app.Ports) > 64 {
		respondError(w, http.StatusBadRequest, errors.New("an application needs 1–64 port mappings"))
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	rules := make([]forward, 0, len(a.rules)+len(app.Ports))
	found := false
	for _, rule := range a.rules {
		if app.ID != "" && rule.application() == app.ID {
			found = true
			continue
		}
		rules = append(rules, rule)
	}
	if app.ID != "" && (!found || !ruleName.MatchString(app.ID)) {
		respondError(w, http.StatusNotFound, errors.New("application no longer exists; refresh before saving"))
		return
	}
	if app.ID == "" || len(app.ID) > 48 {
		credential, err := randomCredential()
		if err != nil {
			respondError(w, http.StatusInternalServerError, err)
			return
		}
		app.ID = "app-" + credential[:16]
	}
	for index, port := range app.Ports {
		port.Name = fmt.Sprintf("%s-%d", app.ID, index+1)
		// Convert legacy IDs that already fill the frp name limit into a fresh ID.
		if len(port.Name) > 63 {
			respondError(w, http.StatusBadRequest, errors.New("application id is too long; use a shorter legacy name before converting"))
			return
		}
		port.Annotations = map[string]string{applicationID: app.ID, applicationName: app.Name}
		rules = append(rules, port)
	}
	a.save(w, r, rules, http.StatusOK)
}

func (a *agent) applicationRules(w http.ResponseWriter, r *http.Request, enabled *bool, remove bool) {
	a.mu.Lock()
	defer a.mu.Unlock()
	found := false
	rules := make([]forward, 0, len(a.rules))
	for _, rule := range a.rules {
		if rule.application() == r.PathValue("id") {
			found = true
			if remove {
				continue
			}
			rule.Enabled = enabled
		}
		rules = append(rules, rule)
	}
	if !found {
		respondError(w, http.StatusNotFound, errors.New("application does not exist"))
		return
	}
	a.save(w, r, rules, http.StatusOK)
}

func (a *agent) enableApplication(w http.ResponseWriter, r *http.Request) {
	var change struct {
		Enabled *bool `json:"enabled"`
	}
	if !readForwardRequest(w, r, &change) {
		return
	}
	if change.Enabled == nil {
		respondError(w, http.StatusBadRequest, errors.New("enabled is required"))
		return
	}
	a.applicationRules(w, r, change.Enabled, false)
}

func (a *agent) removeApplication(w http.ResponseWriter, r *http.Request) {
	a.applicationRules(w, r, nil, true)
}
