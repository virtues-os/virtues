---
title: GPU and NPU acceleration
description: Make search faster with a GPU or NPU by running your own embedding server and pointing Virtues at it.
updated: 2026-12-08
reviewed: 2026-12-08
---

Search runs on your server's CPU unless you point it elsewhere. To run it on a
GPU or NPU, first install the drivers by following your hardware vendor's
guide. Then follow these two steps:

1. **Set up an embedding server** on a port of its own, such as `8080`. It must
   answer `POST /v1/embeddings`. llama.cpp's `llama-server` does, and so do
   Ollama and vLLM. For the requirements and an example, see
   [Set up a custom embedding server](/docs/inference).
2. **Point Virtues at it.** Choose **On an embedding server I run** when the
   installer asks **How should search run?**. On a server that's already
   installed, run this in a terminal on your server:

```bash
virtues configure-inference --embed-url http://127.0.0.1:8080
```

The command checks the new server and prints the command that restarts Virtues.
Once Virtues restarts, search runs on your embedding server.

To go back to the CPU on Linux, run this in a terminal on your server:

```bash
sudo virtues configure-inference --recommended
```

A single command that does both steps is coming soon.
