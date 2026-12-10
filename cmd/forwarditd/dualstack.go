package main

import (
	"errors"
	"fmt"
	"net"
	"strconv"
	"time"
)

// Verify the kernel actually accepts both families on wildcard TCP and UDP sockets.
// A disabled IPv6 stack must produce an explicit error rather than an IPv4 fallback.
func requireDualStack() error {
	tcp, err := net.Listen("tcp", "[::]:0")
	if err != nil {
		return fmt.Errorf("IPv4 + IPv6 are required: %w", err)
	}
	defer tcp.Close()
	if tcp.Addr().(*net.TCPAddr).IP.To4() != nil {
		return errors.New("IPv6 is disabled; IPv4 + IPv6 are required")
	}
	port := strconv.Itoa(tcp.Addr().(*net.TCPAddr).Port)
	for _, host := range []string{"127.0.0.1", "::1"} {
		conn, err := net.DialTimeout("tcp", net.JoinHostPort(host, port), time.Second)
		if err != nil {
			return fmt.Errorf("dual-stack TCP check for %s: %w", host, err)
		}
		conn.Close()
	}
	udp, err := net.ListenUDP("udp", &net.UDPAddr{IP: net.IPv6unspecified})
	if err != nil {
		return fmt.Errorf("dual-stack UDP check: %w", err)
	}
	defer udp.Close()
	if udp.LocalAddr().(*net.UDPAddr).IP.To4() != nil {
		return errors.New("IPv6 UDP is unavailable; IPv4 + IPv6 are required")
	}
	for _, host := range []string{"127.0.0.1", "::1"} {
		target := &net.UDPAddr{IP: net.ParseIP(host), Port: udp.LocalAddr().(*net.UDPAddr).Port}
		conn, err := net.DialUDP("udp", nil, target)
		if err != nil {
			return fmt.Errorf("dual-stack UDP check for %s: %w", host, err)
		}
		_, err = conn.Write([]byte{1})
		conn.Close()
		if err != nil {
			return err
		}
		udp.SetReadDeadline(time.Now().Add(time.Second))
		data := make([]byte, 1)
		if _, _, err := udp.ReadFromUDP(data); err != nil {
			return fmt.Errorf("dual-stack UDP check for %s: %w", host, err)
		}
	}
	return nil
}
