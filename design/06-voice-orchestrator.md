# 06 – A voice orchestrator for iter

**Status: research and design (task #344); `iter listen` is built.** The numbered
sections are the research as it was written. Task 344 built a smaller cut of it, `iter listen` (the
voice loop: whisper small.en, a `claude -p` session running iter's own commands, macOS
`say`), and tasks 347, 351, 402 and 442 extended it: transcripts with both sides, the web's
AI button and `/voice` page on the same conversation, talking through loudspeakers. The
section "What was built, what is still a follow-up" says what runs today. Still a plan:
measuring the larger stack of section 3, the `define` instruction and `propose_task`,
`argv-check`, the fine-tuned model and KittenTTS. `iter mcp` and the bus with its `watch`
exist, but the voice agent still drives iter through the CLI and polls for awaiting tasks.
The doc answers four questions the user asked: *which model can I talk to, can it run on my
machine (Apple M1, 8 GB), what are the alternatives, and how does it drive iter?*

**Short answer.** A voice assistant that drives iter runs on this M1 **with
the ears and the mouth local and the brain in the cloud**: whisper.cpp
(large-v3-turbo, q5_0) hears, KittenTTS 2 speaks, Claude (`claude -p`) decides
which iter command to run. That adds about 1.3 GB to a machine that already
swaps (section 3). A fully local brain (a 4B tool-calling LLM) does not fit
next to the claude sessions on 8 GB; it does on 16 GB. The assistant knows
iter only through a handful of tools, each one an existing `iter` command
(section 6); the hard part was not the model but three things iter lacked
when this was written: an MCP server, answering a waiting session, and an
event stream (section 8). The first two exist now (`iter mcp`, `iter
session say`/`last`); the third is half met: the bus pushes changes to `iter
mcp`'s `watch`, but `iter listen` still polls. What was built hears with
whisper small.en and speaks with macOS `say`, not the stack above.

Every figure from outside is **cited** with a link (a footnote or an inline
link); a figure taken on this machine says **measured**; an estimate says
*est.* and how it was made. Sources are listed in section 9.

## 1. Model survey on Hugging Face (R1)

A voice assistant is a pipeline of three stages, **STT → LLM → TTS**, or one
**speech-native** model that hears and speaks itself. Below, per stage, the
candidates that run on Apple Silicon, with their size, license, the RAM they
need at a usable quantization and the runtime that runs them on a Mac (Metal,
MLX or Core ML). RAM for a GGUF/ggml model is *est.* as its file size plus
0.2–0.5 GB of buffers and KV cache at a short context; the whisper.cpp README
measures large at 3.9 GB for a 2.9 GiB file[^wcpp], the ratio used for the
whisper rows.

### Speech to text

| Model | Params | License | RAM at usable quant | Mac runtime | Languages | Link |
|---|---|---|---|---|---|---|
| whisper large-v3-turbo | 809M[^turbo] | MIT | q5_0 file 574 MB[^wfiles] → ≈0.8 GB est. | whisper.cpp (Metal; Core ML encoder on the ANE) | 99, Italian included | [card](https://huggingface.co/openai/whisper-large-v3-turbo) |
| whisper small | 244M | MIT | q5_1 file 190 MB[^wfiles]; f16 ~852 MB[^wcpp] | whisper.cpp | 99 | [files](https://huggingface.co/ggerganov/whisper.cpp/tree/main) |
| whisper base | 74M | MIT | q5_1 file 60 MB[^wfiles]; f16 ~388 MB[^wcpp] | whisper.cpp | 99 | [files](https://huggingface.co/ggerganov/whisper.cpp/tree/main) |
| distil-whisper large-v3.5 | 756M[^distil] | MIT | ≈0.8 GB at q5 est. from turbo | whisper.cpp, MLX | English only | [card](https://huggingface.co/distil-whisper/distil-large-v3.5) |
| Moonshine tiny / base | 27M / 61M[^moon] | MIT | < 0.3 GB est. | ONNX on CPU | English only | [card](https://huggingface.co/UsefulSensors/moonshine) |
| Parakeet TDT 0.6B v3 | 600M[^para] | CC-BY-4.0 | ≈1.2 GB at fp16 est. | MLX (parakeet-mlx), NeMo | 25 European, Italian included | [card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) |

The base and small parameter counts are OpenAI's (74M, 244M; turbo is "~8x"
the speed of large)[^whisper].
**Pick for 8 GB: whisper large-v3-turbo at q5_0 in whisper.cpp.** It is
multilingual (the user may speak Italian), has the best accuracy of the
small-memory options, and q5_0 halves the f16 file (1.6 GB[^wfiles]) with no
audible loss for commands; whisper.cpp runs its encoder on the Neural Engine
through Core ML, "more than 3x faster than CPU-only"[^wcpp]. Fall back to
`small` (190 MB) when memory is tight. distil-whisper and Moonshine are
English only; Parakeet is fast and accurate but has no whisper.cpp/GGUF build
and needs a Python MLX process.

### Tool-calling LLM (the brain, when local)

| Model | Params | License | RAM at Q4_K_M | Tool calling | Mac runtime | Link |
|---|---|---|---|---|---|---|
| Qwen3 4B Instruct 2507 | 4.0B[^q4b] | Apache-2.0 | file 2.50 GB[^q4bg] → ≈3.0 GB est. | yes, BFCL-v3 61.9[^q4b] | llama-server (Metal), MLX | [card](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507) |
| Qwen3 1.7B | 1.7B | Apache-2.0 | file 1.11 GB[^q17g] → ≈1.4 GB est. | yes (smaller, less reliable) | llama-server, MLX | [GGUF](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF) |
| Llama 3.2 3B Instruct | 3.21B[^llama] | Llama 3.2 Community License | file 2.02 GB[^llamag] → ≈2.4 GB est. | yes, BFCL V2 67.0[^llama] | llama-server, MLX | [card](https://huggingface.co/meta-llama/Llama-3.2-3B-Instruct) |
| Phi-4-mini instruct | 3.8B[^phi] | MIT | file 2.49 GB[^phig] → ≈3.0 GB est. | yes, `<\|tool\|>` format; "could hallucinate function names"[^phi] | llama-server, MLX | [card](https://huggingface.co/microsoft/Phi-4-mini-instruct) |
| Gemma 3n E2B | 5–6B raw (the card says both), 2B effective[^g3n] | Gemma terms (gated) | file 3.03 GB[^g3ng] → ≈3.4 GB est. | no claim on the card[^g3n] | llama-server (text), MLX | [card](https://huggingface.co/google/gemma-3n-E2B-it) |

**Pick (when local): Qwen3 4B Instruct 2507 at Q4_K_M** — the best tool-calling
score of the group, Apache-2.0, and a 4-bit K-quant is the usual floor below
which small models start to break JSON. On 8 GB it does not fit next to the
sessions (section 3), so it is the 16 GB answer and the offline fallback in
its 1.7B size.

### Text to speech

| Model | Params | License | Size | Voices / languages | Mac runtime | Link |
|---|---|---|---|---|---|---|
| KittenTTS 2 Nano | 17M[^kitten] | Apache-2.0 code; see section 2 | 17 MB int8, 8.8 MB int4[^kitten] | 8 languages[^kitten] | ONNX on CPU | [repo](https://github.com/KittenML/KittenTTS) |
| KittenTTS 2 Mini | 82M[^kmini] | Apache-2.0[^kmini] | 82.7 MB int8, 47.5 MB int4[^kmini] | 118 voices, 16 languages incl. Italian[^kmini] | ONNX on CPU | [card](https://huggingface.co/KittenML/kitten-tts-2-mini) |
| KittenTTS 0.8 nano | 15M[^knano08] | Apache-2.0 | 25 MB int8[^knano08] | 8 English voices | ONNX on CPU | [card](https://huggingface.co/KittenML/kitten-tts-nano-0.8-int8) |
| Kokoro-82M | 82M[^kokoro] | Apache-2.0 | ~300 MB, ~80 MB quantized[^kokoroonnx] | 54 voices, 8 languages incl. Italian[^kokoro] | kokoro-onnx (CPU), MLX | [card](https://huggingface.co/hexgrad/Kokoro-82M) |
| Piper (it_IT paola, medium) | VITS | GPL-3.0 engine[^piper], per-voice license | 63 MB[^pipervoice] | 35 languages | ONNX on CPU | [voice](https://huggingface.co/rhasspy/piper-voices/tree/main/it/it_IT/paola/medium) |

All three fit anywhere; the choice is quality and license (section 2).

### Speech-native (hears and speaks, or hears and thinks)

| Model | Params | License | RAM | Tool calling | Usable on 8 GB with tools? | Link |
|---|---|---|---|---|---|---|
| Moshi (moshiko MLX q4) | 7B temporal transformer[^moshi] | CC-BY-4.0 | ≈4 GB est. at q4 from 7B | **no**: "cannot access tools"[^moshimlx] | **No** — no tools, English only | [card](https://huggingface.co/kyutai/moshiko-mlx-q4) |
| Qwen2.5-Omni-3B | 6B listed[^omni] | qwen-research | 18.38 GB min at BF16, 15 s video[^omni] | not on the card | **No** — memory, license | [card](https://huggingface.co/Qwen/Qwen2.5-Omni-3B) |
| Ultravox v0.5 Llama-3.2-1B | 0.7B listed[^ultravox] | MIT | ≈1.5 GB est. at bf16 | not on the card; text out only[^ultravox] | **No** as the brain — no documented tool calls, no speech out | [card](https://huggingface.co/fixie-ai/ultravox-v0_5-llama-3_2-1b) |
| Voxtral Mini 3B | 3B (5B listed)[^voxtral] | Apache-2.0 | ~9.5 GB GPU RAM bf16[^voxtral] | **yes**, "function calling straight from voice"[^voxtral] | **No** at bf16; maybe at 4-bit (unverified) | [card](https://huggingface.co/mistralai/Voxtral-Mini-3B-2507) |
| Gemma 3n E4B (audio in) | 4B effective[^g3n] | Gemma terms | file 4.54 GB Q4_K_M[^g3n4g] | no claim[^g3n] | **No** — too big with the sessions | [GGUF](https://huggingface.co/unsloth/gemma-3n-E4B-it-GGUF) |

**No speech-native model is usable on 8 GB with tool calling today.** Voxtral
Mini is the one to watch: Apache-2.0, Italian, and tool calls from audio; at
4-bit it would be ≈2.5–3 GB (*est.*), which is the 16 GB answer for an
all-local assistant.

## 2. KittenTTS on its own (R2)

The user named KittenTTS (github.com/KittenML/KittenTTS[^kitten]) as the
starting point. It is now two families:

| | KittenTTS 2 Nano | KittenTTS 2 Mini | KittenTTS 0.8 nano | Kokoro-82M |
|---|---|---|---|---|
| Params | 17M[^kitten] | 82M[^kmini] | 15M[^knano08] | 82M[^kokoro] |
| Size on disk | 17 MB int8[^kitten] | 82.7 MB int8 / 47.5 MB int4[^kmini] | 25 MB int8[^knano08] | ~80 MB quantized[^kokoroonnx] |
| Voices | 8 languages[^kitten] | 118 voices, 16 languages, Italian (Giulia, Chiara, Marco, Luca)[^kmini] | 8 English voices[^knano08] | 54 voices, 8 languages[^kokoro] |
| License | Apache-2.0 code; weights per repo[^kitten] | Apache-2.0 models and voices[^kmini] | Apache-2.0[^knano08] | Apache-2.0[^kokoro] |
| CPU speed | "real time on a CPU", Pico 40–50 MB peak[^kitten] | "several times realtime on Apple silicon"[^kitten] | no figure | "near real-time on macOS M1"[^kokoroonnx] |

The large KittenTTS 2 (1.7B, 492–954 MB) has its own "Stellon Labs Community
License"[^kitten] and needs PyTorch or a llama.cpp fork: not for this machine
and not needed for short spoken replies.

**CPU real-time factor: not measured.** A benchmark script (load the model,
synthesize a 10-second reply three times, report synthesis/audio seconds and
peak RSS) was prepared, but installing `kittenml` into a throwaway
environment was refused by the session's permission check, so no figure is
claimed beyond the vendor's own words above. Measuring it is the first step
of the follow-up task (section 8).

**Recommendation: KittenTTS 2 Mini, int8, ONNX on CPU.** Against Kokoro it is
the same size (82M), the same license, has twice the voices and twice the
languages (Italian voices with Italian names), installs with one `pip install
kittenml`[^kitten] and needs no `espeak-ng` (Kokoro's `misaki` G2P does[^kokoro]).
Keep **Nano** (17 MB) as the low-memory switch. Kokoro is the better-known
quality reference and has an MLX port; the choice flips to Kokoro if a
listening test finds Mini's Italian or English worse, or if Mini turns out
slower than real time on the M1 (the measurement above). Piper is the
fallback with the most languages, but its engine is GPL-3.0[^piper].

## 3. Memory on an 8 GB M1 (R3)

**Measured** on this machine (Apple M1, 8 GB = 8,589,934,592 bytes,
`sysctl hw.memsize`), during a normal working day with a browser, the Claude
desktop app and twelve `claude` CLI processes open (`ps -axo rss`, `vm_stat`,
`sysctl vm.swapusage`):

| What is already there | Memory | Source |
|---|---|---|
| Wired (kernel, GPU) | 1.89 GB | measured (`vm_stat`, 115,224 pages × 16 KB) |
| Compressor, occupied | 3.29 GB, holding ≈16 GB of compressed pages | measured (`vm_stat`) |
| Swap in use | 3.56 GB of 4 GB | measured (`sysctl vm.swapusage`) |
| claude CLI sessions (12 processes) | 0.95 GB RSS | measured (`ps`) |
| Claude desktop app | 0.66 GB RSS | measured (`ps`) |
| Browser (Zen, 26 processes) | 1.20 GB RSS | measured (`ps`) |
| Everything else (macOS, 471 processes) | 2.12 GB RSS | measured (`ps`) |

RSS undercounts: most of what these processes hold sits compressed or in
swap. **The machine is already full** — every byte the assistant adds is paid
in more compression and more swapping, i.e. in latency for the sessions.

### The recommended local stack and what it adds

| Stage | Model, quant, runtime | Adds | Source |
|---|---|---|---|
| Push-to-talk + VAD | hotkey; Silero VAD inside whisper.cpp | ≈0.02 GB est. | [whisper.cpp](https://github.com/ggml-org/whisper.cpp) |
| STT | whisper large-v3-turbo q5_0, whisper.cpp server, Metal + Core ML | ≈0.8 GB est. (574 MB file) | [files](https://huggingface.co/ggerganov/whisper.cpp/tree/main) |
| Brain | Claude through `claude -p` (cloud) | ≈0.08 GB, one more claude process | measured (0.95 GB / 12 processes) |
| TTS | KittenTTS 2 Mini int8, onnxruntime CPU | ≈0.25 GB est. (83 MB model + runtime) | [card](https://huggingface.co/KittenML/kitten-tts-2-mini) |
| Orchestrator | the voice loop (Python), audio buffers | ≈0.15 GB est. | measured order of a Python process here (0.07 GB RSS) |
| **Total added** | | **≈1.3 GB** | sum of the rows above (est. and measured) |

Against the 8 GB: wired (1.89 GB) and the compressor (3.29 GB) alone take
5.2 GB; what the apps ask for is ≈16 GB of pages squeezed into those 3.3 GB
plus 3.6 GB on swap, roughly twice the physical RAM. Adding ≈1.3 GB is bearable *if* something gives way: closing the
Claude desktop app while talking frees 0.66 GB, about half of it. Swap in
`small` for turbo (≈0.4 GB less) and KittenTTS 2 Nano for Mini (≈0.15 GB
less) and the stack adds ≈0.75 GB.

A local brain on top is a different matter: Qwen3 4B at Q4_K_M is ≈3.0 GB
(*est.*, 2.50 GB file[^q4bg]), more than double the whole stack, and Metal
wants it wired, not swapped. With the sessions open it would push several GB
of their memory into swap.

**Can it run locally on this M1 8 GB? Yes, with one compromise:** STT and TTS
run locally (≈1.3 GB, or ≈0.75 GB in the light variant); the brain stays in
the cloud (Claude). **No** for an all-local assistant (local LLM brain) while
claude sessions, a browser and the desktop app are open: total would be
≈4.3 GB on a machine with none free.

### What 16 GB and 32 GB unlock

| RAM | What fits next to macOS, a browser and ~10 claude sessions | Source |
|---|---|---|
| 8 GB | STT + TTS local (≈1.3 GB), brain in the cloud; Qwen3 1.7B (≈1.4 GB est.) only as an offline fallback with sessions closed | this section; [Qwen3 1.7B GGUF](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF) |
| 16 GB | all local: whisper turbo + Qwen3 4B Q4_K_M (≈3.0 GB est.) + KittenTTS Mini, ≈4.3 GB in total | [Qwen3 4B GGUF](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF) |
| 16 GB | or speech-native in: Voxtral Mini at 4-bit (≈3 GB est., unverified) replaces STT + brain, with tools from voice | [Voxtral](https://huggingface.co/mistralai/Voxtral-Mini-3B-2507) |
| 32 GB | Voxtral Mini at bf16 (~9.5 GB) or Gemma 3n E4B (4.54 GB Q4_K_M) as an all-in-one, plus a 7–8B tool-calling model for the `define` step locally | [Voxtral](https://huggingface.co/mistralai/Voxtral-Mini-3B-2507), [Gemma 3n E4B](https://huggingface.co/unsloth/gemma-3n-E4B-it-GGUF) |

Speed is the other limit of a local brain on the base M1, independent of
RAM: llama.cpp measures a 7B Q4_0 at ≈118 tokens/s prompt processing and ≈14
tokens/s generation on the M1[^llamabench]. A 4B is roughly twice that (*est.*):
a first turn with ≈1,500 tokens of tool schemas takes ≈6 s before the first
word, later turns less with llama-server's prompt cache.

## 4. Cloud alternatives (R4)

| Option | Cost per minute | Latency | Tool calling | Privacy | Source |
|---|---|---|---|---|---|
| OpenAI Realtime, gpt-realtime-2.1 | ≈$0.019 in + ≈$0.077 out of audio (from $32 / $64 per 1M audio tokens; 600 tokens per minute heard, 1,200 per minute spoken) | 1.58 s mean response (Cekura) | yes, function calls in the session | audio leaves the machine to OpenAI | [pricing](https://developers.openai.com/api/docs/pricing), [token rates](https://developers.openai.com/api/docs/guides/realtime-costs), [latency](https://telnyx.com/resources/voice-ai-latency-benchmark) |
| OpenAI Realtime, gpt-realtime-mini | ≈$0.006 in + ≈$0.024 out ($10 / $20 per 1M) | not measured by a third party | yes | as above | [pricing](https://developers.openai.com/api/docs/pricing) |
| Gemini Live (gemini-3.x live) | $0.005 in + $0.018 out of audio; free tier available | no comparable figure | yes (Live API function calling) | free tier: data "used to improve products"; paid tier needed for privacy | [pricing](https://aistudio.google.com/docs/pricing) |
| ElevenLabs Agents (Speech Engine) | $0.080 (+ LLM on its Realtime product) | 1,424 ms median, 1,768 ms p95 (Openbenchmarks) | yes (client/server tools) | audio and transcript at ElevenLabs | [pricing](https://elevenlabs.io/pricing/api), [latency](https://telnyx.com/resources/voice-ai-latency-benchmark) |
| Deepgram Voice Agent API | $0.075 standard, $0.163 advanced | no comparable figure | yes (function calling) | audio at Deepgram | [pricing](https://deepgram.com/pricing) |
| Cloud STT + local or Claude brain: Groq whisper-large-v3-turbo | $0.04 per hour of audio (10 s minimum per request) | fast batch, not streaming | n/a (STT only) | audio at Groq | [Groq](https://console.groq.com/docs/model/whisper-large-v3-turbo) |
| Cloud STT: OpenAI gpt-4o-mini-transcribe | $0.003 | batch | n/a | audio at OpenAI | [pricing](https://developers.openai.com/api/docs/pricing) |
| Cloud STT: Deepgram Nova-3 streaming | $0.0048 mono, promo | streaming | n/a | audio at Deepgram | [pricing](https://deepgram.com/pricing) |

Latency figures come from different benchmarks with different methods and
must not be compared across rows[^lat]; a local pipeline was not measured
either, since nothing is built.

**What it would cost.** Talking to iter is short commands, not calls: say 20
minutes of audio a day, a third of it the assistant speaking. A speech-to-
speech service (OpenAI Realtime, ElevenLabs, Deepgram) then costs ≈$0.6–1.6
a day (*est.*); cloud STT alone costs less than a cent a day; the brain is
Claude, already paid for by the Claude Code plan when it runs as `claude -p`.

**The fallback design.** The assistant is three replaceable stages behind
one tool layer; the tools (section 6) never change, only who hears, thinks
and speaks:

- **Default (8 GB):** local STT (whisper.cpp) → Claude via `claude -p` →
  local TTS (KittenTTS). Only text leaves the machine, never audio.
- **STT moves to the cloud** when the machine is short of memory
  (`memory_pressure` free below ~15 %, or swap over 3.8 GB of 4) or when
  whisper's per-utterance time passes ~3 s: the orchestrator unloads
  whisper.cpp and posts the clip to gpt-4o-mini-transcribe (or Groq). Audio
  then leaves the machine; the assistant says so once.
- **Brain falls back to local** when the network is down: Qwen3 1.7B on
  llama-server, with **read-only tools only** (`list_tasks`, `task_status`,
  `awaiting_sessions`); anything with a side effect waits until the cloud is
  back.
- **TTS never moves**: it is the smallest stage and the one heard on every
  turn.
- **Speech-to-speech cloud** (OpenAI Realtime, Gemini Live) is an *opt-in
  mode*, not a fallback: it replaces all three stages and gets the same tool
  schemas as function calls. Worth it only if the local pipeline's turn time
  proves too slow in use.

## 5. Brain options (R9)

The brain turns a transcript into a tool call. Three ways, compared:

| Option | Model | Latency per command | Cost per command | RAM on the M1 | Fit with `define` | Source |
|---|---|---|---|---|---|---|
| (a) Claude, `claude -p` | Sonnet / Haiku via the Claude Code plan | 2.2–2.3 s for a one-word reply (CLI start included) | within the plan | ≈0.08 GB | same harness that runs the sessions; `define` can run as a subagent | measured (`time claude -p --model haiku`, 2.318 s; `--model sonnet`, 2.173 s) |
| (a') Claude API tool use | Claude Haiku 5.5, $0.10 / $0.50 per MTok | ≈1 s est. (no CLI start) | ≈$0.0004 for 3k in + 200 out | none (HTTP) | tool use is native; `define` is one more call on a stronger model | [pricing](https://platform.claude.com/docs/en/about-claude/pricing) |
| (a'') Claude API, Sonnet 5.5 | $2 / $10 per MTok | ≈1.5 s est. | ≈$0.008 per command | none | best for `define` itself | [pricing](https://platform.claude.com/docs/en/about-claude/pricing) |
| (b) local LLM on llama-server | Qwen3 4B Instruct 2507 Q4_K_M | ≈6 s first turn, ≈2–3 s cached (est. from M1 7B ≈118 / 14 tok/s) | free | ≈3.0 GB est. | `define` still goes to Claude (too hard for 4B) | [M1 bench](https://github.com/ggml-org/llama.cpp/discussions/4167), [GGUF](https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF) |
| (c) tiny fine-tuned NL→argv | FunctionGemma 270M, Qwen3-0.6B or SmolLM2-360M | < 0.5 s est. (≈30 output tokens) | free | 0.25–0.4 GB (Q4_K_M files 253 / 397 / 271 MB) | only maps commands; `define` stays on Claude | [FunctionGemma](https://huggingface.co/unsloth/functiongemma-270m-it-GGUF), [Qwen3-0.6B](https://huggingface.co/unsloth/Qwen3-0.6B-GGUF), [SmolLM2](https://huggingface.co/bartowski/SmolLM2-360M-Instruct-GGUF) |

**(a) Claude now.** `claude -p` reuses the login, the plan and the harness
that iter already drives; the measured 2.2 s is mostly process start, so the
orchestrator keeps one Claude process alive per conversation (`claude -p
--input-format stream-json`) instead of one per turn, and gives it iter's
tools through MCP (section 6). The API (Haiku 5.5) is faster to first token
and costs fractions of a cent, but needs an API key and its own bill. Either
way the `define` step is a call on a stronger model (Sonnet or Opus) with the
instruction of section 7.

**(b) Small local LLM.** Qwen3 4B is the best small tool caller, but on the
M1 it costs ≈3 GB the machine does not have and a slow first turn. It stays
the 16 GB option and, at 1.7B, the read-only offline fallback.

**(c) Tiny fine-tuned NL→iter argv model.** The idea: iter's command surface
is small and fully described, so a 270M–600M model can learn to map "start
the voice task" to `["session", "new", "Iter/344"]` with no general
knowledge at all.

- **Candidates:** FunctionGemma 270M (made for this: base 58 % → 85 % after
  a task fine-tune on Mobile Actions; 288 MB, 551 MB peak RSS, 0.3 s to first
  token on a phone CPU[^fg]; Gemma terms), Qwen3-0.6B (Apache-2.0, 397 MB
  Q4_K_M[^q06g]), SmolLM2-360M (Apache-2.0, 271 MB Q4_K_M[^smolg]).
- **Training pairs:** generated, not hand-written. A script reads
  `crates/iter-cli/src/help_snapshot.txt` (every `===== iter <path>` block:
  usage, arguments, options and their possible values) and emits, per
  allow-listed command, argv templates with typed slots (task label, status,
  format). Claude writes 30–50 spoken paraphrases per template, in English
  and Italian, with real task names drawn from `iter task list --format
  json`. The command lines that `argv_tests.rs` already parses with clap (the
  worker, ingest and hook argv) are added as seed pairs. Target format: the
  `tools` JSONL that `mlx_lm.lora` reads[^mlxlora] (a `messages` list with a
  `tool_calls` reply, one tool `iter` taking `argv: string[]`).
- **Training:** MLX LoRA on the M1 with the memory switches LORA.md lists
  (`--batch-size 1`, `--num-layers 8`, `--grad-checkpoint`)[^mlxlora]. For a
  0.3–0.6B base that is ≈1.5–3 GB of RAM and tens of minutes for ~3,000 pairs
  (*est.*; the only published timing is a 7B at ≈250 tokens/s on a 32 GB M1
  Max[^mlxlora]); run it with the sessions closed. Export: fuse, then GGUF
  for llama-server.
- **Eval:** **exact-match argv** on **held-out** utterances — whole
  paraphrase groups and some task names never seen in training, so the
  score measures generalization, not memory. A miss is any token different.
  Target before it replaces (a): ≥ 95 % on read-only commands, ≥ 99 % on
  side-effect commands, else (a) stays.
- **Safety at run time:** the model's argv is never executed as is. It is
  parsed with **clap** first (the same `Args::try_parse_from` the argv tests
  use; iter needs a small `iter internal argv-check` for this, section 8),
  checked against the allow list (no `done`, no `delete`), and side effects
  are read back for a spoken confirmation.

**Recommendation: start with (a), Claude through `claude -p`**, behind a tool
interface that does not depend on Claude: the same tool names and JSON
schemas (section 6). Then (c) can replace the command-mapping half without
touching the orchestrator, while `define` stays on Claude.

## 6. The interface: talking to iter's tools (R5)

**Principle.** The voice model has no memory of its own beyond the current
conversation. What it knows about the projects it asks iter, every turn,
through a few tools; what it does it does through iter's CLI. One tool, one
existing `iter` command — or a named gap.

### The tools

| Tool | Runs | Side effect | Confirm by voice |
|---|---|---|---|
| `list_tasks(status?, project?)` | `iter task list --format json [--status S] [--project P]` | none | no |
| `task_status(task)` | `iter task info <project>/<task>` and `iter task plan <project>/<task> --show --format json` (the checklist with each step's state) | none | no |
| `awaiting_sessions()` | `iter task list --format json --status awaiting` | none | no |
| `propose_task(transcript, project)` | `define` on a stronger model (section 7), questions loop, then `iter task new <project> --name <name>` (body on stdin) | creates a task | **yes**: reads back the name and asks "create it?" |
| `start_task(task)` | `iter session new <project>/<task>` | worktree, branch, tmux session | **yes**: "start a session on X?" |
| `run_task(task, instruction)` | `iter task solve <project>/<task> --instruction <name> --yes` | a headless agent works | **yes** |
| `answer_session(task, text)` | **gap**: no iter command types into a session's claude (section 8) | sends text to the agent | **yes**: reads the text back |

**Never exposed:** marking a task done (`iter task done`) and every `delete`
(`iter task delete`, `iter project delete`, `iter tag delete`). Closing work and
destroying data stay with the keyboard. Nothing in the allow list can change
the iter config, the instructions or the user's notes.

**`iter session new`, not `iter session start`.** The task description says
"`iter session start`", but in iter today `session start` only *records time*
for a tmux-less project ("manually start a session … when the tmux hooks
aren't in play"); `session new` is the one that creates the worktree and
branch and, with tmux on, the `<project>/<task>` session with `claude` and the
`complete` prompt pasted in. So `start_task` runs **`iter session new`**.
The prompt is pasted *unsent*: the voice tool presses Enter only after the
user's spoken yes, which needs the same send-text gap as `answer_session`.
For a task the user wants solved without watching, `run_task` runs
`iter task solve --yes` instead (headless; not for interactive instructions
like `complete`).

**propose_task, step by step.** The voice model only transcribes the user's
words and passes them on; it does not write the task.

1. The user talks; the voice model collects the whole transcript (the user
   ends with "that's it").
2. `propose_task` sends the transcript, the project name, and the project's
   onboarding (what `iter wiki` already knows) to a stronger model with the
   `define` instruction (section 7).
3. `define` returns either **questions** (at most three) or a **task** (name,
   body). Questions are read aloud; the answers are appended to the
   transcript and step 2 runs again — at most two rounds, then `define` must
   produce a task with its doubts listed in the body.
4. The assistant reads back the name and one line of the body and asks to
   create it. On yes: `iter task new <project> --name "<name>"` with the body
   on standard input (`--description` reads stdin when it is not a
   terminal). iter prints the label; the assistant says it.

**How the assistant learns a session is awaiting input.** Since task 340, the
claude in a session reports through Claude Code hooks: `Stop` and
`Notification` run `iter internal agent awaiting`, `UserPromptSubmit` and
`PreToolUse` run `… working` (`crates/iter-core/src/workspace/claude_hooks.rs`;
since task 343 the hook names no task and finds it like every command, so
sessions sharing a folder each mark their own); the hook leaves an `awaiting` marker in the task folder, and `iter task list
--status awaiting` reports the tasks whose tmux session exists and is marked
(attached or not).

- **Now: poll.** The orchestrator runs `iter task list --format json --status
  awaiting` every 10 s (measured: 0.032 s per call) and diffs it with the
  last answer; a new entry is spoken at the next pause: "the voice task is
  waiting for you". Cheap, needs nothing new.
- **Later: hook push.** An event stream from iter (`iter events`, section 8)
  that the same hooks feed, so the assistant hears "awaiting" the moment it
  happens instead of within 10 s.

**Answering an awaiting session.** The user says "tell it yes, go on".
`answer_session` must deliver text to the claude running in tmux session
`<project>/<task>`. iter has no command for that today: it would be a
`tmux send-keys` behind a new `iter session say <task> <text>` (section 8).
Until then the assistant reads the question (the last assistant message from
the session's transcript) and the user answers at the keyboard.

**Transport: MCP over stdio.** Two ways to give the brain the tools:

- **MCP stdio** (`iter mcp`, a gap): one server, the schemas defined once in
  iter; Claude Code (`claude -p --mcp-config`), the Claude API's MCP
  connector and most local runtimes speak it; tools change with iter, not
  with each client.
- **JSON tool schemas over the CLI**: the orchestrator holds the schemas and
  shells out to `iter …`. Works today, with no change to iter.

The design picks **MCP stdio as the target, the CLI schemas as the first
step**: the first prototype wraps `iter` in the orchestrator (no iter change),
then `iter mcp` moves the same schemas into iter so the fine-tuned model of
section 5 and any client share them.

### Dialogue flow

```
 you ──(push-to-talk)──▶ whisper.cpp ──text──▶ brain (Claude, tools only)
                                                    │
                    ┌───────────────────────────────┼─────────────────────────────┐
                    ▼                               ▼                             ▼
            read-only tool                 side-effect tool                  propose_task
     list_tasks / task_status /      start_task / run_task /           transcript ──▶ define
       awaiting_sessions               answer_session                   (stronger model)
                    │                               │                             │
                    │                     "start X? yes/no" ◀─ TTS        questions? ──yes──▶ TTS asks,
                    │                               │ yes                         │ no           you answer,
                    ▼                               ▼                             ▼              loop (≤ 2)
         iter task list --format json     iter session new <task>      "create <name>?" ◀─ TTS
         iter task info <task>            iter task solve … --yes               │ yes
                    │                               │                  iter task new --name
                    └──────────────┬────────────────┴─────────────────────────────┘
                                   ▼
                          result ──▶ brain ──▶ KittenTTS ──▶ you

 meanwhile: every 10 s  iter task list --format json --status awaiting
            new entry ──▶ "task X is waiting for you" (spoken at the next pause)
```

## 7. The `define` instruction (R6)

The full text the stronger model gets. It is written here, **not installed**
into `instructions/`: it becomes `instructions/define.md` with the
follow-up task that builds `propose_task`.

```markdown
---
description: Turn a spoken transcript into a task for iter, or ask what is missing
interactive: false
---

You turn what the user said aloud into a task of the project {{project.name}}.
The transcript comes from speech recognition: expect missing punctuation,
misheard words, repetitions and the user changing their mind mid-sentence.
Later sentences win over earlier ones.

## What the project already knows

{{onboarding}}

## The transcript

{{transcript}}

## What to do

1. Work out what the user wants done, and why, in their own terms. Fix
   obvious misrecognitions only when the project's vocabulary above makes
   the right word clear (a crate, a command, a page); otherwise keep the word.
2. Decide whether you can write the task. You can when you know what done
   looks like. You cannot when the goal itself is ambiguous (two readings
   lead to different work) or a choice only the user can make is open.
3. If you cannot, reply with questions only: at most three, each answerable
   in one short spoken sentence, most important first. No preamble.
4. If you can, reply with the task:
   - `name`: an imperative title of at most 8 words, in the user's language.
   - `body`: markdown, short. What the user asked, in plain words; what done
     looks like; what is out of scope if the user said so; and, under
     "Open points", anything still unsure. Quote the user's own phrase for
     anything you inferred.
5. Do not plan the work, do not estimate, do not invent requirements. Do not
   create the task yourself: the assistant reads it back and asks first.

Reply as JSON, exactly one of:
{"questions": ["...", "..."]}
{"task": {"name": "...", "body": "..."}}
```

After the second round of answers the orchestrator adds one line to the
transcript, "Write the task now; list remaining doubts under Open points", so
the loop always ends.

## 8. Gaps and follow-ups (R7)

What iter needs for this design, each worded as a task that `iter task new
--name` can create:

1. **Measure the local voice stack on the M1.** Install whisper.cpp
   (large-v3-turbo q5_0, Core ML encoder) and KittenTTS 2 Mini/Nano; record
   per-utterance STT time, TTS real-time factor and peak RSS with the
   sessions open; confirm or correct section 3.
2. **Add `iter mcp`: an MCP stdio server exposing the voice tools.** The
   tools of section 6 with JSON schemas; read-only tools plain, side-effect
   tools flagged so a client asks to confirm; done and delete never exposed.
3. **Answer an awaiting session from the CLI: `iter session say <task>
   <text>`.** Types text into the claude of the task's tmux session (and an
   `--enter` for the pasted `complete` prompt); refuses when the session is
   not live. Also `iter session last <task>`: the last assistant message, so
   the assistant can read the question aloud.
4. **Add an event stream: `iter events`.** One JSON line per state change
   (awaiting, working, live, running, done), fed by the same claude hooks
   and runs that compute the states today, so the voice assistant and the
   web page are pushed changes instead of polling.
5. **Add `iter internal argv-check`.** Parses an argv with clap without
   running it and prints the subcommand path or the error; the gate for any
   model-written command line.
6. **Write the `define` instruction and `propose_task`.** Install section 7
   as `instructions/define.md`, add the questions loop, create the task with
   `iter task new --name`.
7. **Build the voice orchestrator prototype** (outside the crates, e.g.
   `tools/voice/`): push-to-talk, whisper.cpp, `claude -p` with the CLI tool
   schemas, KittenTTS, the awaiting poll, spoken confirmations, and the
   fallback switches of section 4.
8. **Fine-tune a tiny NL→iter argv model.** Generate pairs from
   `help_snapshot.txt` and the argv tests, LoRA-train FunctionGemma 270M and
   Qwen3-0.6B with MLX, report exact-match on held-out utterances; replace
   brain (a) for command mapping only if it passes the section 5 targets.

## What was built, what is still a follow-up

Task 344 built a smaller cut of item 7, inside the workspace: `iter listen`, the crate
`iter-voice` behind the cargo feature `voice` of `iter-cli` (README, "Talking to iter").
`voice` is a default feature since task 351: a plain build compiles whisper.cpp (it needs
cmake); `--no-default-features --features web,mcp` leaves it out.

Built:

- **Ears.** cpal capture, mono 16 kHz, an energy gate that ends a turn after 0.8 s of
  silence (no push-to-talk); the turn is transcribed at once but handed on only after 1.5 s
  of audio with no new speech, so a pause to think joins two bursts into one turn at no
  extra wait; then whisper **small.en q5_1** on Metal through whisper-rs,
  with whisper.cpp's Silero VAD dropping what is not speech. Smaller than the
  large-v3-turbo of section 3: the user's values were the smaller model and less memory.
  Both models are fetched with `curl` into `<config dir>/models/` on the first run.
- **Transcripts.** Each turn is appended to `<config dir>/transcripts/YYYY-MM-DD/HHMM.md`
  (`transcripts_dir` in iter.yaml); one file per conversation (`HHMM-2.md` for a second one
  in the same minute). Since task 347 it holds both sides, `- HH:MM:SS text` for the user and
  `- HH:MM:SS **iter:** text` for the agent, and the voice agent's session id as a comment
  under the heading (`<!-- session: <id> -->`); announcements and the closing question stay
  out. Files written before then (the user's lines only) read the same way.
- **Brain.** Option (b) of section 5 without MCP: one `claude -p` session per conversation
  (`haiku` by default), resumed turn after turn, running iter's own commands through
  its Bash tool under an allow list (reads, `iter task new --name`, `iter session new`,
  `iter task solve --instruction plan --yes`, task notes). No done, delete, edit, stop or
  push. The confirmations are rules of `instructions/voice.md`; what makes it safe is the
  run's permissions, whatever the user's own Claude settings: `dontAsk`, only the Bash,
  Read, Grep and Glob tools, `--setting-sources ""` (no user settings or hooks; the OAuth
  login still works) and a deny list of every destructive `iter` subcommand, which wins
  over any allow rule. The user opens the same session with `claude --resume <id>` from the transcripts
  folder.
- **Mouth.** macOS `say` rather than KittenTTS, one run per sentence, so what the user
  heard is known to the sentence.
- **Barge-in** (round 4). The microphone is heard all the time (with loudspeakers too since
  task 402, below). The loop is one thread that never blocks: the brain and
  the mouth are started, polled at least every 0.1 s and stopped. Speech (the gate's 0.15 s
  of loud audio) while claude thinks kills the run (SIGKILL: a trial showed the session
  then resumes and the agent knows what it ran, which SIGINT hides); in the first 5 s of
  the spoken reply it stops `say` and throws the reply away; either way everything the
  user said goes as one message, after an `[iter: ...]` note that what ran is done. Later
  than 5 s the reply stands and the note says which sentences were heard. A turn with no
  words resumes the reply where it was cut. The session is kept (no `--fork-session`; a
  headless `/undo` does not exist), so the agent remembers its commands; it looks before
  creating, and commands already run stay run.
- **No headphones** (task 402). Through loudspeakers the microphone hears `say`. No echo
  cancellation: macOS voice-processing I/O (AUVoiceProcessingIO) cancels only what plays
  through its own unit, and `say` is another process, so it would mean synthesizing in
  process and replacing cpal and the mouth. A higher gate threshold alone fails (the echo
  is as loud as a voice at arm's length) and a tail alone fails too. Instead a word match:
  while iter talks and for `ECHO_TAIL` (1 s) after, speech does not stop it; the loop sets a
  `talking` flag the ears share, the ears then transcribe the open turn's last 3 s every
  second (`Heard::Words`), and only words that are not what iter said (`echo::is_echo`: under
  2 foreign words and under half of them, none a stop word, is echo) interrupt. A turn begun
  while iter talked whose text is only echo is dropped (not written, not sent). Task 442
  (folds in #418): on real speakers whisper mishears the echo (two foreign words and more), so
  the echo still became a user turn; now the ears discard at the audio level: they remember up
  to when the `talking` flag was up and transcribe a turn or a draft only from after it (a turn
  with no speech left gives no words). `Heard::Words` still hear the whole open turn, but only
  decide a barge-in, never text. A stop word (stop, wait, hold, pause, quiet, enough, iter) not
  said by iter is never echo, so "stop" merged into the echo stops the reply. On real speakers
  whisper rarely writes "stop" over iter's voice: it reads it as one short foreign word ("so",
  "still", "Store", "is"). So the one foreign word's place decides: put between two words iter
  said in a row or before the talk's first word, it is the user; in place of a spoken word
  ("axe" for "access") or last in whisper's window it is echo. The last word is never trusted:
  the window ends mid-speech every second and whisper reads the cut word there as anything
  ("webp-", seen live stopping iter on its own voice). iter must never stop itself; a missed stop
  can be said again. Every `Words` while iter talks is judged, also those of a turn the gate
  opened just before iter began. Risk left: a misheard echo word whisper adds between two of
  iter's words stops it falsely; it only stops it, never makes text. Open: a stop said over the
  reply is often missed (whisper merges it into the echo). After a barge-in
  the tail is `BARGE_TAIL` (0.3 s: `say` is killed at once) so the user's next words are kept;
  if they say nothing more, iter stays stopped and the next turn carries the note. The cost: a
  barge-in on a reply about a second later, and the words said over iter are lost (they only
  stop it).
- **Awaiting.** A poll every 10 s of `agent::state::task_states`; a task newly awaiting
  is said once.
- **Answering a waiting session** (round 5, item 3). The claude hooks record what was
  asked in the task's `awaiting` marker (first line `question` or `notice`, then the text):
  `Stop` its `last_assistant_message`; a `Notification` the pending tool call read from the
  transcript (a menu's questions and options, the command a permission is for), never over
  a recorded question. `iter session last` prints it; `iter session say <task> -m <text>`
  sends to the claude in that session whenever it idles at its input, waiting or not
  (task 412): the text is pasted bracketed into the `claude` window and Enter pressed,
  checking claude took it (Enter once more if not), and the marker is removed. `-m` is
  optional: without it a prompt pasted there but left unsent is sent. A message is refused
  while an unsent paste fills the box, and any say is refused while a dialog is open (the
  user answers it in the session) or when claude no longer runs there and the task's
  worktree is gone. A window back at its shell (a reboot), or missing, while the worktree
  lives gets `claude --continue` and the resume prompt first, the message after it (task
  444). A dialog is not answered by voice: the agent reads it and offers `iter
  session open`, which switches to the session inside tmux or opens an Alacritty window on
  it (else prints the attach command). A trial showed an interactive transcript does not
  yet hold the reply when `Stop` runs, so the transcript is read for it only when the
  field is missing, and only past the last prompt.
- **The web** (task 351). `iter serve` shows an AI button in the navbar, a bottom chat and
  a `/voice` page on the same conversation as `iter listen`, through files in the
  transcripts folder: `listen.pid` says a listen runs (one at a time), a turn typed while it
  runs goes to `inbox/` and joins the loop, `listen.paused` pauses it. With no listen
  running the server asks the same voice agent itself, resuming the latest conversation
  when it has a session and its last line is under 10 minutes old. So the brain, the
  transcripts and the closing ingest live in `iter_core::voice`, which has no whisper in it;
  `iter-voice` keeps the ears, the mouth and the loop.
- **Closing.** Ctrl-C or 10 minutes of silence closes a conversation, and its transcript
  is ingested (`iter wiki ingest --transcript`) into the wiki of each project the agent
  names when asked at close (one more turn in the same session, kept out of the
  transcript), where the notes win. With no project named (chit-chat, `--no-agent`) no
  ingest runs and the command is printed: falling back to the current project ingested
  a microphone test. A word match over the
  transcript was dropped: a project named after a common word got every conversation.

Item 2 was built apart from the voice loop: `iter mcp` serves iter's tools over stdio to
an agent that manages tasks, but the voice agent still runs the CLI through its Bash tool.
Item 4 is half met: iter's writes publish on a bus (`iter_core::bus`) that `iter mcp`'s
`watch` waits on, with no `iter events` command, and `iter listen` still polls every 10 s.

Still follow-ups: items 1 (measure the larger stack; the check of task 344 measures
small.en only), 4 for the voice loop (wait on the bus instead of the poll), 5, 6 (the `define` run on a stronger
model before the task exists: today the agent offers the `plan` instruction after creating
it) and 8. Also: KittenTTS or any neural voice, a long-lived stream-json agent instead of
one `claude` process per turn (lower latency, and a reply spoken while it is written),
echo cancellation (task 402 chose a word match instead), a neural VAD for the interruption
instead of the energy gate (typing interrupts today), undoing a command already run, choosing in a menu or a permission prompt by voice, push-to-talk or a wake word, and languages
other than English.

## 9. Sources (R8)

Every external figure in this doc is **cited** — a footnote or inline link
on the same table row or sentence. Figures taken on this machine are marked
**measured** (memory with `ps`, `vm_stat`, `sysctl`; latency with `time`);
estimates say *est.* and how they were derived. Model file sizes come from
the Hugging Face API file listings of the repos linked. Prices were read on
2026-11-29 and will go stale first.

- whisper.cpp README (memory table, Core ML, license): https://github.com/ggml-org/whisper.cpp
- whisper.cpp ggml model files: https://huggingface.co/ggerganov/whisper.cpp/tree/main
- whisper model sizes: https://github.com/openai/whisper
- whisper large-v3-turbo: https://huggingface.co/openai/whisper-large-v3-turbo
- distil-whisper large-v3.5: https://huggingface.co/distil-whisper/distil-large-v3.5
- Moonshine: https://huggingface.co/UsefulSensors/moonshine
- Parakeet TDT 0.6B v3: https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3
- Qwen3 4B Instruct 2507: https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507
- Llama 3.2 3B Instruct: https://huggingface.co/meta-llama/Llama-3.2-3B-Instruct
- Phi-4-mini instruct: https://huggingface.co/microsoft/Phi-4-mini-instruct
- Gemma 3n E2B: https://huggingface.co/google/gemma-3n-E2B-it
- KittenTTS: https://github.com/KittenML/KittenTTS
- KittenTTS 2 Mini: https://huggingface.co/KittenML/kitten-tts-2-mini
- Kokoro-82M: https://huggingface.co/hexgrad/Kokoro-82M
- kokoro-onnx: https://github.com/thewh1teagle/kokoro-onnx
- Piper: https://github.com/OHF-Voice/piper1-gpl
- Moshi: https://github.com/kyutai-labs/moshi
- Qwen2.5-Omni-3B: https://huggingface.co/Qwen/Qwen2.5-Omni-3B
- Ultravox v0.5: https://huggingface.co/fixie-ai/ultravox-v0_5-llama-3_2-1b
- Voxtral Mini: https://huggingface.co/mistralai/Voxtral-Mini-3B-2507
- FunctionGemma 270M: https://huggingface.co/google/functiongemma-270m-it
- OpenAI pricing and Realtime token rates: https://developers.openai.com/api/docs/pricing, https://developers.openai.com/api/docs/guides/realtime-costs
- Gemini pricing: https://aistudio.google.com/docs/pricing
- ElevenLabs API pricing: https://elevenlabs.io/pricing/api
- Deepgram pricing: https://deepgram.com/pricing
- Groq whisper-large-v3-turbo: https://console.groq.com/docs/model/whisper-large-v3-turbo
- Voice agent latency benchmarks (vendor-published roundup): https://telnyx.com/resources/voice-ai-latency-benchmark
- Claude pricing: https://platform.claude.com/docs/en/about-claude/pricing
- llama.cpp Apple Silicon benchmark: https://github.com/ggml-org/llama.cpp/discussions/4167
- MLX LoRA guide: https://github.com/ml-explore/mlx-lm/blob/main/mlx_lm/LORA.md

[^wcpp]: https://github.com/ggml-org/whisper.cpp
[^whisper]: https://github.com/openai/whisper
[^wfiles]: https://huggingface.co/ggerganov/whisper.cpp/tree/main
[^turbo]: https://huggingface.co/openai/whisper-large-v3-turbo
[^distil]: https://huggingface.co/distil-whisper/distil-large-v3.5
[^moon]: https://huggingface.co/UsefulSensors/moonshine
[^para]: https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3
[^q4b]: https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507
[^q4bg]: https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF
[^q17g]: https://huggingface.co/unsloth/Qwen3-1.7B-GGUF
[^q06g]: https://huggingface.co/unsloth/Qwen3-0.6B-GGUF
[^llama]: https://huggingface.co/meta-llama/Llama-3.2-3B-Instruct
[^llamag]: https://huggingface.co/bartowski/Llama-3.2-3B-Instruct-GGUF
[^phi]: https://huggingface.co/microsoft/Phi-4-mini-instruct
[^phig]: https://huggingface.co/unsloth/Phi-4-mini-instruct-GGUF
[^g3n]: https://huggingface.co/google/gemma-3n-E2B-it
[^g3ng]: https://huggingface.co/unsloth/gemma-3n-E2B-it-GGUF
[^g3n4g]: https://huggingface.co/unsloth/gemma-3n-E4B-it-GGUF
[^kitten]: https://github.com/KittenML/KittenTTS
[^kmini]: https://huggingface.co/KittenML/kitten-tts-2-mini
[^knano08]: https://huggingface.co/KittenML/kitten-tts-nano-0.8-int8
[^kokoro]: https://huggingface.co/hexgrad/Kokoro-82M
[^kokoroonnx]: https://github.com/thewh1teagle/kokoro-onnx
[^piper]: https://github.com/OHF-Voice/piper1-gpl
[^pipervoice]: https://huggingface.co/rhasspy/piper-voices/tree/main/it/it_IT/paola/medium
[^moshi]: https://github.com/kyutai-labs/moshi
[^moshimlx]: https://huggingface.co/kyutai/moshiko-mlx-q4
[^omni]: https://huggingface.co/Qwen/Qwen2.5-Omni-3B
[^ultravox]: https://huggingface.co/fixie-ai/ultravox-v0_5-llama-3_2-1b
[^voxtral]: https://huggingface.co/mistralai/Voxtral-Mini-3B-2507
[^fg]: https://huggingface.co/google/functiongemma-270m-it
[^smolg]: https://huggingface.co/bartowski/SmolLM2-360M-Instruct-GGUF
[^mlxlora]: https://github.com/ml-explore/mlx-lm/blob/main/mlx_lm/LORA.md
[^llamabench]: https://github.com/ggml-org/llama.cpp/discussions/4167
[^lat]: https://telnyx.com/resources/voice-ai-latency-benchmark
