# syntax=docker/dockerfile:1
# The voice assistant, its search engine and the search by meaning in one image, for a Linux machine with an NVIDIA GPU
# (8 GB or more). Build from the root of the repository:
#   docker build -f services/assistant/Dockerfile -t vnsearch-assistant .
# The models are not inside. They are downloaded into /models when it first starts: about 7 GB. The articles belong in
# /data: a folder from outside, or put into an image of your own with Dockerfile.data.
FROM rust:1.100-slim-bookworm AS search
WORKDIR /src
COPY services/search/Cargo.toml services/search/Cargo.lock ./
COPY services/search/src ./src
COPY services/search/resources ./resources
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin server && cp target/release/server /server

FROM caddy:2-alpine AS gate

FROM python:3.12-slim
RUN apt-get update && apt-get install -y --no-install-recommends libgomp1 && rm -rf /var/lib/apt/lists/*
RUN --mount=type=cache,target=/root/.cache/pip pip install torch==2.10.0 --index-url https://download.pytorch.org/whl/cu126
COPY services/assistant/laptop/requirements.txt /tmp/requirements.txt
RUN --mount=type=cache,target=/root/.cache/pip pip install -r /tmp/requirements.txt
WORKDIR /app
COPY --from=gate /usr/bin/caddy /usr/local/bin/caddy
COPY --from=search /server /app/services/search/server
COPY services/search/resources services/search/resources
COPY services/assistant services/assistant
COPY ml ml
RUN ln -s /models/weights services/assistant/weights && ln -s /data services/search/data \
 && useradd --create-home app && mkdir -p /models /data
ENV HF_HOME=/models/huggingface PYTHONUNBUFFERED=1 PYTHONUTF8=1 TZ=Asia/Ho_Chi_Minh ASSISTANT_NO_LOG=1 \
    XDG_DATA_HOME=/models XDG_CONFIG_HOME=/tmp
EXPOSE 8000
CMD ["bash", "services/assistant/start.sh"]
