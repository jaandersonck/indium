# indium
indium is a lightweight agent harness written in Rust.

the goal is to make a programmatic interface for creating agents, and the primary product is a tui coding agent.

## design
i took a software design course in my second year (csc207 @ uoft) which teaches solid principles, clean architecture
and design patterns in java. there are things i like about clean architecture, and things i think are excessive. 
nonetheless, it was an opportunity to learn some important ideas of design. i've been drawn
to a slightly simpler approach that's growing to resemble model view controller, working within rust's rules.

at a high level, **View**, **Controller** and **Agent** work together to form the user interface. they all communicate
via channels, rather than delegation (which solves the issue of ownership / multiple mutable references). 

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
