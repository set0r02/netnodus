FROM golang:1.22-alpine AS builder
WORKDIR /app

COPY go.mod go.sum* ./
RUN go mod download

COPY . .
RUN CGO_ENABLED=0 GOOS=linux go build -o /netnodus-server ./cmd/server

FROM alpine:3.20
WORKDIR /app
COPY --from=builder /netnodus-server /app/netnodus-server

ENV NETNODUS_ADDR=":8080"
ENV NETNODUS_DATA_FILE="/app/data/devices.json"
EXPOSE 8080

ENTRYPOINT ["/app/netnodus-server"]
