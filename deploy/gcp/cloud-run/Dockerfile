# Cloud Run wrapper around the published ReasonDB image.
# Cloud Run exposes a single $PORT — this entrypoint maps it to REASONDB_PORT.
# Cluster Console (port 5173) is not started here; use AWS/Azure/VM deploys for the UI.
FROM brainfishai/reasondb:latest

ENV REASONDB_HOST=0.0.0.0
ENV REASONDB_PATH=/tmp/reasondb.redb

COPY entrypoint-cloudrun.sh /usr/local/bin/entrypoint-cloudrun.sh
RUN chmod +x /usr/local/bin/entrypoint-cloudrun.sh

ENTRYPOINT ["/usr/local/bin/entrypoint-cloudrun.sh"]
CMD []
