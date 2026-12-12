# syntax=docker/dockerfile:1
FROM gcr.io/distroless/cc-debian13:nonroot
ARG TARGETARCH
WORKDIR /app
COPY --chmod=755 bin/${TARGETARCH}/yanrr-transcription yanrr-transcription
COPY --from=gcr.io/distroless/cc-debian13:nonroot --chown=65532:65532 /home/nonroot /data
ENV YANRR_TRANSCRIPTION_GATEWAY__LISTEN=0.0.0.0:3002 \
    YANRR_TRANSCRIPTION_GATEWAY__DIR=/data/transcription
EXPOSE 3002
ENTRYPOINT ["/app/yanrr-transcription"]
