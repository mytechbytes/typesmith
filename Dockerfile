# TypeSmith Server. Build from the repository root:
#   docker build -t typesmith-server .
# The last step of the build needs much memory. If it is killed, as it can be on
# a machine that gives Docker 8 GB, add --build-arg LTO=thin.
FROM rust:1.95-bookworm AS build
ARG LTO=true
ENV CARGO_PROFILE_RELEASE_LTO=$LTO
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p typesmith-server

FROM debian:bookworm-slim
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
COPY --from=build /src/target/release/typesmith-server /usr/local/bin/
RUN useradd --system --uid 10001 --no-create-home typesmith \
    && mkdir -p /data /etc/typesmith \
    && chown typesmith /data \
    && printf 'data_dir = "/data"\nlisten = "0.0.0.0:8080"\n' > /etc/typesmith/config.toml
# Where the commands look for config.toml, so `docker exec` needs no options.
WORKDIR /etc/typesmith
USER typesmith
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["typesmith-server"]
CMD ["serve"]
