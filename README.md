# indium
indium is a lightweight agent harness written in rust. my goal with this project is to get my hands dirty with programming agents; to make an extensible and programmatic api for both interactive and autonomous use.

## features
indium is intentionally lightweight, but also still a work in progress. it currently has two hardcoded tools:
- shell, which runs locally
- web search, which runs as a server tool call on the openrouter api (to be decoupled later)

with these tools, you can already do quite a bit.  

## running on your machine
populate a `.env` file with:

```
OPENROUTER_API_KEY=sk-or-...
OPENROUTER_MODEL=deepseek/deepseek-v4.1-flash-1214
```

then:

```
cargo run
```
