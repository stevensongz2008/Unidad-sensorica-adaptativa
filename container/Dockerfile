# SensorNode RS — API + dashboard web
# Multi-arquitectura: python:3.12-slim existe para amd64 y arm64.
# Nombre completo para que Podman no dependa de unqualified-search-registries.
FROM docker.io/library/python:3.12-slim

ENV PYTHONDONTWRITEBYTECODE=1 \
    PYTHONUNBUFFERED=1 \
    SENSORNODE_DB=/data/sensornode.db \
    SENSORNODE_WEB=/app/web \
    SENSORNODE_MAX_ROWS=200000

WORKDIR /app

COPY container/requirements.txt /app/requirements.txt
RUN pip install --no-cache-dir -r /app/requirements.txt

COPY container/app.py /app/app.py
COPY web /app/web

RUN groupadd --system --gid 10001 app \
    && useradd --uid 10001 --gid app --home-dir /app --no-create-home app \
    && mkdir -p /data \
    && chown -R app:app /app /data

USER app
VOLUME ["/data"]
EXPOSE 8080

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD python -c "import urllib.request; urllib.request.urlopen('http://127.0.0.1:8080/health', timeout=4)"

STOPSIGNAL SIGTERM
CMD ["uvicorn", "app:app", "--app-dir", "/app", "--host", "0.0.0.0", "--port", "8080", "--proxy-headers"]
