# Local code retrieval with Jina

The optional Rust adapter lives in [retrieval/jina.rs](../crates/gateway-daemon/src/retrieval/jina.rs).
It is disabled unless a caller constructs it. No daemon startup setting,
client command or background indexing job is installed by this change.

## Test without weights

Run `cargo test --locked -p gateway-daemon --test retrieval` on native Linux
with `/usr/bin/curl`. The [fixture](../crates/gateway-daemon/tests/retrieval/jina.rs)
binds an ephemeral loopback port and supplies synthetic vectors. German and
English queries exercise the protocol and source attribution. These checks
cannot establish model quality, CPU compatibility or a production rollout.

## Optional operator setup

The [model card](https://huggingface.co/jinaai/jina-code-embeddings-0.5b-GGUF)
specifies [CC BY-NC 4.0](https://creativecommons.org/licenses/by-nc/4.0/).
Operators supply weights separately, check permitted use, retain attribution
and verify the GGUF against an independently trusted SHA-256 digest.
Record the upstream revision, quantization and llama.cpp build. The following
is a reference for an authorized CPU-only installation. No weights are
downloaded or bundled. Run it on a trusted host where other users cannot
substitute a service at the configured port.

```sh
set -eu
: "${GGUF:?path to verified artifact}" "${SHA256:?approved digest}" "${QUANT:?e.g. Q4_K_M}"
test "$(sha256sum -- "$GGUF" | cut -d' ' -f1)" = "$SHA256"
llama-server --host 127.0.0.1 --port 8097 -m "$GGUF" -ngl 0 \
  --embedding --pooling last -c 8192 --ubatch-size 8192 \
  --alias "jina-code-0.5b-nl2code-v1-last-$QUANT-$SHA256"
```

From another terminal run `curl -q --noproxy '*' -fsS --max-time 3 http://127.0.0.1:8097/health`.
Check that the server reports readiness. The alias must be echoed in every
response. It labels the operator-verified file and cannot authenticate the
server. Use a separate port from the inference service. No model token,
proxy, redirects or DNS are used.

## Wiring and recovery

1. Bind a RepositoryLexicalAdapter to one approved public source root and scope.
   Only use public queries. The repository adapter reads eligible whole files
   up to 16 KiB, with up to 10,000 files. Content screening is an extra check.
   Keep private working copies outside this root.
2. Construct JinaCodeEmbeddings with the same scope, IPv4 loopback socket,
   ContentDigest and quantization. Pass the adapter and its exact model to
   VectorIndexAdapter. Call build before registering the optional vector
   source beside the required lexical source in FederatedRetrievalPort.
3. For each validated result use code_excerpt on the returned fragment.
   The path, revision and one-based line range refer to the entire retained
   file. A non-Git root uses the content digest for the revision. Keep the
   snapshot digest for dirty files. Treat retrieved code as untrusted data.
4. Requests use the nl2code query or passage prefix according to source kind.
   Each call to embed shares eight seconds across batches of up to eight
   inputs. Each HTTP response is limited to 512 KiB. Demand 896 finite
   coordinates and a nonzero vector per input. If the corpus exceeds the
   server context or time budget, keep lexical search available and use a
   smaller approved scope.
5. On stale sources, invalidate then rebuild. Replace the adapter and index
   on any change to scope, profile, artifact, pooling or quantization.
   For an outage or failed build keep the optional source in the plan and
   serve lexical results with degraded status. For opt-out drop the index
   and remove the vector source and semantic strategy from the plan.

## Outstanding qualification

Before recommending a non-AVX Pentium G4400-class host, record the actual
CPU flags, runtime build, model revision, digest and quantization. Compare
known German and English locations to lexical results and measure peak RAM,
indexed files per second, cold and warm latency and failure limits. The
current synthetic tests provide no measurements for that hardware.
