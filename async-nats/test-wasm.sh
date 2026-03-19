#!/bin/bash

# WASM WebSocket Test Runner
# This script starts a local NATS server and runs WASM tests against it

set -e

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

echo -e "${YELLOW}🚀 Starting WASM WebSocket Test Suite${NC}"

# Check if wasm-pack is installed
if ! command -v wasm-pack &> /dev/null; then
    echo -e "${RED}❌ wasm-pack not found. Installing...${NC}"
    cargo install wasm-pack
fi

# Start NATS server in background
echo -e "${YELLOW}🔧 Starting NATS server with WebSocket support...${NC}"
NATS_PID=""

# Function to cleanup on exit
cleanup() {
    if [ ! -z "$NATS_PID" ]; then
        echo -e "${YELLOW}🛑 Stopping NATS server (PID: $NATS_PID)...${NC}"
        kill $NATS_PID 2>/dev/null || true
        wait $NATS_PID 2>/dev/null || true
    fi
}

# Set trap to cleanup on script exit
trap cleanup EXIT


# Start the server with WebSocket config
nats-server --config tests/configs/ws.conf &
NATS_PID=$!

# Wait for server to start
echo -e "${YELLOW}⏳ Waiting for NATS server to be ready...${NC}"
sleep 3

# Check if server is running
if ! kill -0 $NATS_PID 2>/dev/null; then
    echo -e "${RED}❌ Failed to start NATS server${NC}"
    exit 1
fi

echo -e "${GREEN}✅ NATS server started (PID: $NATS_PID)${NC}"

# Run WASM tests
echo -e "${YELLOW}🧪 Running WASM tests in browser...${NC}"

# Choose browser (prefer Chrome, fallback to Firefox)
BROWSER_FLAG="--chrome"
if ! command -v google-chrome &> /dev/null && ! command -v chromium &> /dev/null; then
    if command -v firefox &> /dev/null; then
        BROWSER_FLAG="--firefox"
        echo -e "${YELLOW}📱 Using Firefox for tests${NC}"
    else
        echo -e "${RED}❌ No supported browser found (Chrome/Chromium/Firefox)${NC}"
        exit 1
    fi
else
    echo -e "${YELLOW}📱 Using Chrome for tests${NC}"
fi

# Run the WASM tests
wasm-pack test --headless $BROWSER_FLAG --features websockets -- --test websocket_test

echo -e "${GREEN}✅ WASM WebSocket tests completed successfully!${NC}"
