FROM rust:1.100-slim-bookworm AS build
WORKDIR /app
COPY . .
# Debug by default: a release build of 500+ crates takes several times longer,
# which only pays off for a real deployment.
ARG PROFILE=debug
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    cargo build --locked $( [ "$PROFILE" = release ] && echo --release ) --target-dir /out \
    && cp "/out/$PROFILE/laranas" /laranas

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates optipng pngquant \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --user-group laranas
WORKDIR /app
COPY --from=build /laranas /usr/local/bin/laranas
# The frontend is built on the host (`bun run build`) and ships from public/build.
COPY --from=build /app/public ./public
COPY --from=build /app/resources/views ./resources/views
COPY --from=build /app/storage ./storage
RUN chown -R laranas:laranas /app/storage
USER laranas
ENV SERVER_HOST=0.0.0.0
EXPOSE 8000
CMD ["laranas", "serve"]
