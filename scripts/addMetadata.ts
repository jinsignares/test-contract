import fs from "fs";
import path from "path";
import { createUmi } from "@metaplex-foundation/umi-bundle-defaults";
import {
  createMetadataAccountV3,
  updateMetadataAccountV2,
  findMetadataPda,
} from "@metaplex-foundation/mpl-token-metadata";
import {
  createSignerFromKeypair,
  keypairIdentity,
  publicKey,
  PublicKey,
} from "@metaplex-foundation/umi";

async function main() {
  // ---- CONFIG ----
  const network = process.env.SOLANA_NETWORK || "devnet"; // devnet | mainnet-beta
  const mintAddress = process.env.TOKEN_MINT_ADDRESS as string; // required
  const keypairFile =
    process.env.KEYPAIR_PATH || "./keypairs/mint-authority-dev.json";
  const metadataFile = process.env.METADATA_PATH || "./metadata/dev-meta.json";

  if (!mintAddress) {
    throw new Error("Missing TOKEN_MINT_ADDRESS env var");
  }

  // ---- INIT UMI ----
  const rpc =
    network === "mainnet-beta"
      ? "https://api.mainnet-beta.solana.com"
      : "https://api.devnet.solana.com";

  const umi = createUmi(rpc);

  // ---- LOAD KEYPAIR ----
  const secret = JSON.parse(fs.readFileSync(keypairFile, "utf8"));
  const kp = umi.eddsa.createKeypairFromSecretKey(Uint8Array.from(secret));
  const signer = createSignerFromKeypair(umi, kp);

  umi.use(keypairIdentity(kp));

  // ---- LOAD METADATA JSON ----
  const metadata = JSON.parse(
    fs.readFileSync(path.resolve(metadataFile), "utf8")
  );

  const mint: PublicKey = publicKey(mintAddress);
  // ---- CREATE METADATA ACCOUNT ----
  try {
    await createMetadataAccountV3(umi, {
      mint: mint,
      mintAuthority: signer,
      updateAuthority: signer,
      data: {
        name: metadata.name,
        symbol: metadata.symbol,
        uri: metadata.uri,
        sellerFeeBasisPoints: metadata.sellerFeeBasisPoints || 0,
        creators: null,
        collection: null,
        uses: null,
      },
      isMutable: true,
      collectionDetails: null,
    }).sendAndConfirm(umi);

    console.log(
      `✅ Metadata added to mint ${mintAddress} on ${network} using ${metadataFile}`
    );
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
  } catch (error: any) {
    if (
      error.message?.includes("0xc7") ||
      error.message?.includes("Expected account to be uninitialized")
    ) {
      console.log("Metadata account already exists, updating instead...");
      const metadataPda = findMetadataPda(umi, { mint });

      await updateMetadataAccountV2(umi, {
        metadata: metadataPda,
        updateAuthority: signer,
        data: {
          name: metadata.name,
          symbol: metadata.symbol,
          uri: metadata.uri,
          sellerFeeBasisPoints: metadata.sellerFeeBasisPoints || 0,
          creators: null,
          collection: null,
          uses: null,
        },
        isMutable: true,
      }).sendAndConfirm(umi);

      console.log(
        `✅ Metadata updated for mint ${mintAddress} on ${network} using ${metadataFile}`
      );
    } else {
      throw error; // Re-throw if it's a different error
    }
  }
}

main().catch((err) => {
  console.error("❌ Error adding metadata:", err);
  process.exit(1);
});
