# indium
Indium is an agent harness/programmatic interface for creating agents. The primary application of this interface
in this repository is an interactive TUI.

## Design
indium is under active development, and design decisions are still being made. Currently, indium works effectively
through Agent/View/Controller to interact with the user. These different parts communicate primarily via channels,
rather than delegation we'd maybe see in other languages, to solve the issue of ownership/multiple mutable references.

## features
Tools can be defined and injected with minimal overhead for developmenrt of agents. For the TUI, the two available tools
are `Shell` and `ExaSearch`.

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
