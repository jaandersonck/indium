# indium
indium is a lightweight agent harness written in Rust.

the goal is to make a programmatic interface for creating agents, and the primary product is a tui coding agent.

## features
indium currently has a builtin shell tool, and web search with exa.ai

tools can be designed and injected with minimal overhead, see above mentioned tools' implementations in tools.rs

## running on your machine
populate a `.env` file with:

```
OPENROUTER_API_KEY=...
OPENROUTER_MODEL=any llm
EXA_API_KEY=...
```

then:

```
cargo run
```
