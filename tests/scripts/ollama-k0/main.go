// Isolated RCA-365 probe. Run serially against one instrumented CPU slot.
package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"time"

	"golang.org/x/sys/unix"
)

const budget = 5 * time.Second
const limit = 256
const base = "http://127.0.0.1:11434"

func check(err error) {
	if err != nil {
		panic(err)
	}
}

func require(ok bool, why string) {
	if !ok {
		panic(why)
	}
}

func now() time.Duration {
	var ts unix.Timespec
	check(unix.ClockGettime(unix.CLOCK_MONOTONIC, &ts))
	return time.Duration(ts.Nano())
}

type event struct {
	kind                                string
	at                                  time.Duration
	pid, slot, seq, max, tokens, reason int
}

var runner int
var sequence int
var control time.Duration

func observe(kind string, max int, until time.Duration) event {
	for now() < until {
		data, err := os.ReadFile("/tmp/k0.events")
		if err != nil && !os.IsNotExist(err) {
			panic(err)
		}
		lines := bytes.Split(data, []byte{'\n'})
		i := 3*(sequence-1) + map[string]int{"start": 0, "first": 1, "release": 2}[kind]
		if i < len(lines)-1 {
			var e event
			_, err = fmt.Sscan(string(lines[i]), &e.kind, &e.at, &e.pid, &e.slot, &e.seq, &e.max, &e.tokens, &e.reason)
			check(err)
			if runner == 0 {
				runner = e.pid
			}
			require(e.pid == runner && e.slot == 0 && e.seq == sequence && e.kind == kind && e.max == max, "unmatched runner event")
			return e
		}
		time.Sleep(2 * time.Millisecond)
	}
	panic("missing runner event: " + kind)
}

func send(ctx context.Context, route string, n int) error {
	prompt := "List the integers 1 through 900, one integer per line. Begin now."
	body := map[string]any{"model": "qwen3:1.7b", "stream": false, "think": false,
		"options": map[string]int{"temperature": 0, "seed": 123, "num_ctx": 2048, "num_thread": 4, "num_gpu": 0, "num_predict": n}}
	if route == "chat" {
		body["messages"] = []map[string]string{{"role": "user", "content": prompt}}
	} else {
		body["prompt"] = prompt
	}
	data, err := json.Marshal(body)
	check(err)
	req, err := http.NewRequestWithContext(ctx, "POST", base+"/api/"+route, bytes.NewReader(data))
	check(err)
	req.Header.Set("Content-Type", "application/json")
	req.Close = true
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	require(resp.StatusCode == 200, "unexpected HTTP status")
	var out struct {
		Done   bool
		Reason string `json:"done_reason"`
		Count  int    `json:"eval_count"`
	}
	if err = json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&out); err != nil {
		return err
	}
	require(out.Done && out.Reason == "length" && out.Count == n, "unexpected completion")
	return nil
}

func run(route, mode string, n int) {
	sequence++
	timeout := 90 * time.Second
	if mode == "deadline" {
		timeout = 1500 * time.Millisecond
	}
	begin := now()
	ctx, cancel := context.WithTimeout(context.Background(), timeout)
	defer cancel()
	result := make(chan error, 1)
	go func() { result <- send(ctx, route, n) }()
	start := observe("start", n, begin+60*time.Second)
	first := observe("first", n, begin+60*time.Second)
	require(begin <= start.at && start.at <= first.at && first.tokens == 1, "missing generation start")
	var trigger time.Duration
	if mode == "disconnect" || mode == "deadline" {
		if mode == "deadline" {
			trigger = begin + timeout
			require(first.at < trigger, "deadline before confirmed generation")
			require(errors.Is(<-result, context.DeadlineExceeded), "missing deadline")
		} else {
			time.Sleep(500 * time.Millisecond)
			trigger = now()
			cancel()
			require(errors.Is(<-result, context.Canceled), "missing disconnect")
		}
	} else {
		check(<-result)
	}
	end := observe("release", n, now()+budget)
	require(end.at >= first.at, "release before first token")
	fmt.Printf("%s %s pid=%d slot=%d seq=%d begin_ns=%d start_ns=%d first_ns=%d trigger_ns=%d release_ns=%d reason=%d tokens=%d limit=%d\n",
		route, mode, runner, end.slot, sequence, begin, start.at, first.at, trigger, end.at, end.reason, end.tokens, n)
	if trigger != 0 {
		require(trigger >= first.at && trigger-first.at+budget < control, "insufficient control duration")
		require(end.reason == 2 && end.tokens > 0 && end.tokens < n, "expected DoneReasonConnectionClosed")
		require(end.at >= trigger && end.at-trigger <= budget, "release outside cancellation budget")
		run(route, "recovery", 3)
		require(now()-trigger <= budget, "recovery outside cancellation budget")
		fmt.Printf("release_ms=%d recovered_ms=%d\n", (end.at - trigger).Milliseconds(), (now() - trigger).Milliseconds())
	} else {
		require(end.reason == 1 && end.tokens == n, "expected DoneReasonLength")
		if mode == "control" {
			control = end.at - first.at
			require(control > budget+1500*time.Millisecond, "control too short")
		}
	}
}

func main() {
	http.DefaultClient.Timeout = 90 * time.Second
	ready := false
	for i := 0; i < 100; i++ {
		resp, err := http.Get(base + "/api/version")
		if err == nil {
			var v struct{ Version string }
			check(json.NewDecoder(resp.Body).Decode(&v))
			resp.Body.Close()
			require(v.Version == "0.11.10", "unexpected version")
			ready = true
			break
		}
		time.Sleep(100 * time.Millisecond)
	}
	require(ready, "server unavailable")
	for _, route := range []string{"chat", "generate"} {
		run(route, "warmup", 4)
		run(route, "control", limit)
		run(route, "disconnect", limit)
		run(route, "deadline", limit)
	}
	fmt.Printf("verified_pid=%d sequences=%d\n", runner, sequence)
}
