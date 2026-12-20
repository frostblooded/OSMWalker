# Kani model checker for OSM Walker's pure integer code. Build once:
#   docker build -t osm-walker-kani .claude/skills/formal-verify-osm-walker/kani
FROM rust:1-bookworm
RUN cargo install --locked kani-verifier && cargo kani setup
WORKDIR /src
