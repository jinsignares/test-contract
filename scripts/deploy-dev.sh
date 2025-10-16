#!/usr/bin/env bash
set -e

# Load environment variables
if [ -f .env.dev ]; then
  export $(grep -v '^#' .env.dev | xargs)
else
  echo "❌ .env.dev file not found!"
  exit 1
fi

echo "🚀 Deploying metadata to Devnet mint: $TOKEN_MINT_ADDRESS"

pnpm ts-node scripts/addMetadata.ts

echo "✅ Devnet metadata deployment complete"
