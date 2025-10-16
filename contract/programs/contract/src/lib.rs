use anchor_lang::prelude::*;
use anchor_lang::system_program;
use anchor_spl::associated_token::AssociatedToken;
use anchor_spl::token::{self, MintTo, Token, Transfer};

// Updated to match devnet program configured in Anchor.toml and IDL
// Updated to the deployed devnet program ID from the last `anchor deploy`
declare_id!("CacfSDmP9mWNkULeeZKS2GWAUSr5DyDhT4Pohj1VEzWP");

#[program]
pub mod list_contract {
    use super::*;

    pub fn initialize(ctx: Context<Initialize>) -> Result<()> {
        let state = &mut ctx.accounts.state;
        // Default token price: $0.01 USD (1 cent)
        state.price_usd_cents = 1.0; // 1.0 cents = $0.01
        state.admin = ctx.accounts.admin.key();
        Ok(())
    }

    pub fn update_price(ctx: Context<UpdatePrice>, new_price_usd_cents: f64) -> Result<()> {
        require_keys_eq!(
            ctx.accounts.admin.key(),
            ctx.accounts.state.admin,
            ErrorCode::Unauthorized
        );
        ctx.accounts.state.price_usd_cents = new_price_usd_cents;
        Ok(())
    }

    pub fn buy_tokens(ctx: Context<BuyTokens>, sol_amount: u64) -> Result<()> {
        require!(sol_amount > 0, ErrorCode::InvalidAmount);
        let state = &ctx.accounts.state;
        // Fallback approach: assume a static SOL/USD price if no oracle is available
        // This avoids bringing in pyth-sdk-solana (and rand/getrandom) into the SBF build.
        // You can update this value off-chain and pass in a dynamic conversion by adjusting the program
        // in the future. For now, we conservatively set SOL_USD_FALLBACK.
        const SOL_USD_FALLBACK: f64 = 100.0; // 1 SOL = $100 (adjust via update_price off-chain UI guidance)
        let sol_usd_price: f64 = SOL_USD_FALLBACK;

        // Convert lamports → SOL
        let sol = sol_amount as f64 / 1_000_000_000f64;

        // Convert SOL → USD
        let usd_value = sol * sol_usd_price;

        // Token price in USD (from on-chain state)
        let token_price_usd = state.price_usd_cents as f64 / 100.0;

        // How many whole tokens to mint (in UI units)
        let tokens_to_mint_ui = (usd_value / token_price_usd).floor() as u64;
        require!(tokens_to_mint_ui > 0, ErrorCode::AmountTooSmall);

        // Scale by mint decimals to convert UI units → base units expected by SPL Token
        // e.g., if mint.decimals = 6, 1 UI token = 1_000_000 base units
        let decimals = ctx.accounts.mint.decimals as u32;
        let scale = 10u64.pow(decimals);
        let mint_amount = tokens_to_mint_ui
            .checked_mul(scale)
            .ok_or(ErrorCode::AmountTooSmall)?;

        // Transfer SOL to treasury using system program
        let transfer_ctx = CpiContext::new(
            ctx.accounts.system_program.to_account_info(),
            system_program::Transfer {
                from: ctx.accounts.buyer.to_account_info(),
                to: ctx.accounts.treasury.to_account_info(),
            },
        );
        system_program::transfer(transfer_ctx, sol_amount)?;

        // Mint tokens to buyer using the mint authority signer
        // The mint authority must be the actual authority set on the mint account
        let cpi_accounts = MintTo {
            mint: ctx.accounts.mint.to_account_info(),
            to: ctx.accounts.buyer_token_account.to_account_info(),
            authority: ctx.accounts.mint_authority.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new(cpi_program, cpi_accounts);

        token::mint_to(cpi_ctx, mint_amount)?;

        Ok(())
    }

    /// Deposit LIST tokens from the advertiser's wallet into a program-controlled escrow.
    /// Amount is provided in base units (u64) to fully support fractional tokens.
    pub fn deposit_to_escrow(ctx: Context<DepositToEscrow>, amount_base: u64) -> Result<()> {
        require!(amount_base > 0, ErrorCode::InvalidAmount);

        // Initialize escrow auth PDA if newly created
        let escrow = &mut ctx.accounts.escrow_auth;
        if escrow.advertiser == Pubkey::default() {
            escrow.advertiser = ctx.accounts.advertiser.key();
            escrow.bump = *ctx.bumps.get("escrow_auth").ok_or(ErrorCode::InvalidEscrow)?;
        } else {
            // Ensure the escrow auth belongs to the advertiser
            require_keys_eq!(escrow.advertiser, ctx.accounts.advertiser.key(), ErrorCode::InvalidEscrowOwner);
        }

        // Transfer amount in base units as provided
        let amount = amount_base;

        // Transfer from advertiser ATA → escrow ATA (authority = advertiser)
        let cpi_accounts = Transfer {
            from: ctx.accounts.advertiser_token_account.to_account_info(),
            to: ctx.accounts.escrow_token_account.to_account_info(),
            authority: ctx.accounts.advertiser.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new(cpi_program, cpi_accounts);
        token::transfer(cpi_ctx, amount)?;

        Ok(())
    }

    /// Settle a click by transferring LIST from escrow to the treasury ATA.
    /// Only the admin can call this. Amount provided in base units (u64).
    pub fn settle_click(ctx: Context<SettleClick>, amount_base: u64) -> Result<()> {
        require!(amount_base > 0, ErrorCode::InvalidAmount);

        // Admin check
        require_keys_eq!(ctx.accounts.admin.key(), ctx.accounts.state.admin, ErrorCode::Unauthorized);

        // Use provided base amount
        let amount = amount_base;

        // Signer seeds for escrow PDA authority
        let seeds = &[b"escrow", ctx.accounts.escrow_auth.advertiser.as_ref(), &[ctx.accounts.escrow_auth.bump]];
        let signer = &[&seeds[..]];

        // Transfer from escrow ATA → treasury ATA (authority = escrow_auth PDA)
        let cpi_accounts = Transfer {
            from: ctx.accounts.escrow_token_account.to_account_info(),
            to: ctx.accounts.treasury_token_account.to_account_info(),
            authority: ctx.accounts.escrow_auth.to_account_info(),
        };
        let cpi_program = ctx.accounts.token_program.to_account_info();
        let cpi_ctx = CpiContext::new_with_signer(cpi_program, cpi_accounts, signer);
        token::transfer(cpi_ctx, amount)?;

        Ok(())
    }
}

//
// ----------------- State & Accounts -----------------
//

#[account]
pub struct State {
    pub admin: Pubkey,
    pub price_usd_cents: f64, // e.g. 1 = $0.01 per token
}

#[account]
pub struct EscrowAuth {
    pub advertiser: Pubkey,
    pub bump: u8,
}

#[derive(Accounts)]
pub struct Initialize<'info> {
    #[account(
        init,
        payer = admin,
        space = 8 + 40,
        seeds = [b"state"],
        bump
    )]
    pub state: Account<'info, State>,
    #[account(mut)]
    pub admin: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct UpdatePrice<'info> {
    #[account(
        mut,
        seeds = [b"state"],
        bump
    )]
    pub state: Account<'info, State>,
    pub admin: Signer<'info>,
}

#[derive(Accounts)]
pub struct BuyTokens<'info> {
    #[account(
        mut,
        seeds = [b"state"],
        bump
    )]
    pub state: Account<'info, State>,
    #[account(mut)]
    pub buyer: Signer<'info>,
    #[account(mut)]
    pub treasury: SystemAccount<'info>,

    /// The token mint account
    #[account(
        mut,
        constraint = mint.mint_authority == anchor_lang::solana_program::program_option::COption::Some(mint_authority.key()) @ ErrorCode::InvalidMintAuthority
    )]
    pub mint: Account<'info, token::Mint>,

    /// The buyer's associated token account
    #[account(
        mut,
        constraint = buyer_token_account.mint == mint.key() @ ErrorCode::InvalidTokenAccount,
        constraint = buyer_token_account.owner == buyer.key() @ ErrorCode::InvalidTokenAccount
    )]
    pub buyer_token_account: Account<'info, token::TokenAccount>,

    /// The mint authority that can mint tokens
    /// Must be the actual mint authority set on the mint account
    pub mint_authority: Signer<'info>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct DepositToEscrow<'info> {
    #[account(
        mut,
        seeds = [b"state"],
        bump
    )]
    pub state: Account<'info, State>,
    #[account(mut)]
    pub advertiser: Signer<'info>,
    #[account(
        init_if_needed,
        payer = advertiser,
        space = 8 + 32 + 1,
        seeds = [b"escrow", advertiser.key().as_ref()],
        bump
    )]
    pub escrow_auth: Account<'info, EscrowAuth>,

    #[account(mut)]
    pub mint: Account<'info, token::Mint>,

    #[account(
        mut,
        constraint = advertiser_token_account.mint == mint.key() @ ErrorCode::InvalidTokenAccount,
        constraint = advertiser_token_account.owner == advertiser.key() @ ErrorCode::InvalidTokenAccount
    )]
    pub advertiser_token_account: Account<'info, token::TokenAccount>,

    #[account(
        mut,
        constraint = escrow_token_account.mint == mint.key() @ ErrorCode::InvalidTokenAccount,
        constraint = escrow_token_account.owner == escrow_auth.key() @ ErrorCode::InvalidTokenAccount
    )]
    pub escrow_token_account: Account<'info, token::TokenAccount>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
pub struct SettleClick<'info> {
    #[account(
        mut,
        seeds = [b"state"],
        bump
    )]
    pub state: Account<'info, State>,
    pub admin: Signer<'info>,

    #[account(
        mut,
        seeds = [b"escrow", escrow_auth.advertiser.as_ref()],
        bump = escrow_auth.bump
    )]
    pub escrow_auth: Account<'info, EscrowAuth>,

    #[account(mut)]
    pub mint: Account<'info, token::Mint>,

    #[account(
        mut,
        constraint = escrow_token_account.mint == mint.key() @ ErrorCode::InvalidTokenAccount,
        constraint = escrow_token_account.owner == escrow_auth.key() @ ErrorCode::InvalidTokenAccount
    )]
    pub escrow_token_account: Account<'info, token::TokenAccount>,

    #[account(mut)]
    pub treasury: SystemAccount<'info>,

    #[account(
        mut,
        constraint = treasury_token_account.mint == mint.key() @ ErrorCode::InvalidTokenAccount,
        constraint = treasury_token_account.owner == treasury.key() @ ErrorCode::InvalidTokenAccount
    )]
    pub treasury_token_account: Account<'info, token::TokenAccount>,

    pub token_program: Program<'info, Token>,
    pub associated_token_program: Program<'info, AssociatedToken>,
    pub system_program: Program<'info, System>,
}

#[error_code]
pub enum ErrorCode {
    #[msg("Only admin can call this.")]
    Unauthorized,
    #[msg("Oracle price not available.")]
    NoPrice,
    #[msg("Invalid mint authority. The provided signer is not the mint authority.")]
    InvalidMintAuthority,
    #[msg("Invalid token account. Must be owned by buyer and match the mint.")]
    InvalidTokenAccount,
    #[msg("Price data is too stale")]
    StalePrice,
    #[msg("Invalid price received")]
    InvalidPrice,
    #[msg("Amount must be greater than zero")]
    InvalidAmount,
    #[msg("Amount too small - would mint 0 tokens")]
    AmountTooSmall,
    #[msg("Invalid escrow PDA")]
    InvalidEscrow,
    #[msg("Escrow owner mismatch")]
    InvalidEscrowOwner,
}
