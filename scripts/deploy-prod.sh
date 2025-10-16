#!/usr/bin/env bash
set -e

# Load environment variables
if [ -f .env.prod ]; then
  export $(grep -v '^#' .env.prod | xargs)
else
  echo "❌ .env.prod file not found!"
  exit 1
fi

echo "🚀 Deploying metadata to Mainnet mint: $TOKEN_MINT_ADDRESS"

pnpm ts-node scripts/addMetadata.ts

echo "✅ Mainnet metadata deployment complete"
