# Base images are pinned by digest. Refresh with: docker pull <tag> and docker inspect --format {{index .RepoDigests 0}} <tag>
FROM node:24-trixie-slim@sha256:dba4ec110a0d6a2f5c030319586a231e634325e344b80577e25f9cbf303aa6f7 AS web-builder

WORKDIR /workspace

COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
COPY apps/web/package.json apps/web/package.json
RUN corepack enable && pnpm install --frozen-lockfile

COPY apps/web apps/web
RUN pnpm --filter web build

FROM rust:1.97.1-trixie@sha256:b1b3c9c0d921d7fa0a6d1f9ec7e4eab87f8c8ec97644c3d791450f131dec813f AS rust-builder

WORKDIR /workspace

# cargo-auditable embeds the dependency list in the binary, so image scanners
# (Trivy, Grype, Docker Scout) can see the Rust crates inside a distroless image.
RUN cargo install cargo-auditable --locked --version 0.7.8

COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY apps/server apps/server
COPY tests/stress tests/stress
COPY apps/web/src/app/i18n apps/web/src/app/i18n
COPY apps/web/public/branding apps/web/public/branding
COPY --from=web-builder /workspace/apps/web/dist apps/web/dist
RUN cargo auditable build --profile dist --locked --package palmyra-server --bin palmyra && mkdir /data-root

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd

COPY --from=rust-builder /workspace/target/dist/palmyra /usr/local/bin/palmyra
COPY --from=rust-builder --chown=10001:10001 /data-root /data
COPY --from=rust-builder --chown=10001:10001 /data-root /files

# The database stays in /data; uploaded files go to /files, which can be
# mounted from another disk.
ENV PALMYRA_FILES_DIR=/files
USER 10001:10001
EXPOSE 5487
VOLUME ["/data", "/files"]
# The binary probes its own /health/live: the image has no shell or curl.
HEALTHCHECK --interval=30s --timeout=5s --start-period=30s --retries=3 \
  CMD ["/usr/local/bin/palmyra", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/palmyra"]
