FROM rust:1.100-alpine AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release --locked && rm -r src
COPY art art
COPY src src
ARG SOURCE_COMMIT=dev
RUN touch src/main.rs && SOURCE_COMMIT=$SOURCE_COMMIT cargo build --release --locked

FROM scratch
COPY --from=build /build/target/release/codec-api /codec-api
USER 65534
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --start-interval=1s CMD ["/codec-api", "--check"]
ENTRYPOINT ["/codec-api"]
