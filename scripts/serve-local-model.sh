#!/usr/bin/env bash
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cache="$root/.agentic/local"
model="${AGENTIC_LLAMA_MODEL_FILE:-$cache/models/Qwen3-4B-Instruct-2507-Q4_K_M.gguf}"
alias_name="${AGENTIC_LLAMA_MODEL:-qwen3-4b-instruct-2507}"
runtime_path="$cache/llama-runtime-path"
gpu_layers="${AGENTIC_LLAMA_GPU_LAYERS:-99}"
if [[ ! -r "$runtime_path" ]]; then
    runtime_path="$cache/llama-runtime-cpu-path"
    gpu_layers="${AGENTIC_LLAMA_GPU_LAYERS:-0}"
fi
if [[ ! -r "$runtime_path" || ! -r "$model" ]]; then
    printf "Missing llama.cpp runtime or Qwen GGUF (%s) in %s\n" "$model" "$cache" >&2
    exit 1
fi

read -r runtime < "$runtime_path"
server="$(find "$runtime" -type f -name llama-server -print -quit)"
if [[ ! -x "$server" ]]; then
    printf "No llama-server executable in %s\n" "$runtime" >&2
    exit 1
fi

libraries="$(find "$runtime" -type f -name "lib*.so*" -printf "%h\n" | sort -u | paste -sd :)"
export LD_LIBRARY_PATH="${libraries:+$libraries:}/usr/lib/wsl/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$server" --model "$model" --alias "$alias_name" \
    --host 127.0.0.1 --port 8080 --ctx-size 4096 --parallel 1 --threads 6 \
    --n-gpu-layers "$gpu_layers" --reasoning off --no-ui --metrics \
    --cors-origins http://127.0.0.1:8080 --no-cors-credentials
