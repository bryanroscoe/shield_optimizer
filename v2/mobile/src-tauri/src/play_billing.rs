//! Google Play purchase verification and the Play entitlement source.
//!
//! Pure logic only: no Tauri, no Play calls, no file I/O. The commands in
//! `billing_commands.rs` feed it what the Kotlin adapter returned and persist
//! what it decides.
//!
//! Trust model (v1, no backend): Play signs every purchase's JSON with the
//! app's RSA key (SHA1withRSA). The public half is compiled in from
//! `ATVOPT_PLAY_LICENSE_KEY`. A purchase counts only if that signature verifies
//! and the signed JSON names this package, a Pro product and the PURCHASED
//! state. A patched APK can bypass on-device checks; that is the accepted
//! trade-off for a one-time unlock at this price, and a server verifier can
//! later sit behind the same source without changing the UX.
//!
//! This source never touches the Ed25519 offline license. The two are kept
//! separate and combined only by [`effective_entitlement`].
//!
//! Tips are separate consumable products that grant nothing. They are
//! verified the same way but through [`PlayVerifier::verify_tip`], whose
//! product list shares no id with Pro's, and [`reconcile_tips`] is the only
//! source of the [`ConsumableTip`] tokens the native plugin may consume. A
//! purchase that names any Pro product is never a tip and is never consumed.

use atv_optimizer_core::license::Entitlement;
use base64::Engine as _;
use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Sign, RsaPublicKey};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use tauri_plugin_atv_billing::{response_code, RawPurchase};

/// The standard Pro product: a non-consumable one-time product. The owner
/// creates it in Play Console with exactly this id.
pub const PRO_PRODUCT_ID: &str = "atvopt_pro";

/// Retired pay-more tiers ($9.99 and $19.99 "Support me", offered by the app
/// 2026-11-08 to 2026-11-23 but never created in Play Console, so never sold).
/// The app no longer offers them. They still unlock exactly the same Pro as
/// [`PRO_PRODUCT_ID`], so if one is ever created by mistake its buyer keeps
/// Pro. Never remove them from [`PRO_PRODUCT_IDS`] or reuse the ids.
pub const SUPPORT_PRODUCT_IDS: [&str; 2] = ["atvopt_pro_support_1", "atvopt_pro_support_2"];

/// Every product that unlocks Pro: the standard one first, then the retired tiers.
pub const PRO_PRODUCT_IDS: [&str; 3] = [
    PRO_PRODUCT_ID,
    SUPPORT_PRODUCT_IDS[0],
    SUPPORT_PRODUCT_IDS[1],
];

/// Whether a Play product id is one of ours that unlocks Pro.
pub fn is_pro_product(id: &str) -> bool {
    PRO_PRODUCT_IDS.contains(&id)
}

/// The tip jar: consumable one-time products, buyable any number of times,
/// in the order the app offers them. A tip unlocks nothing. No id here may
/// ever appear in [`PRO_PRODUCT_IDS`] (a test holds the two lists apart).
pub const TIP_PRODUCT_IDS: [&str; 4] = [
    "atvopt_tip_2",
    "atvopt_tip_5",
    "atvopt_tip_10",
    "atvopt_tip_20",
];

/// Whether a Play product id is one of the tip jar's.
pub fn is_tip_product(id: &str) -> bool {
    TIP_PRODUCT_IDS.contains(&id)
}

/// The app's Play licensing public key (Play Console → Monetization setup),
/// base64 DER, supplied at build time. Absent means this build cannot verify
/// purchases, so billing reports itself unavailable and Play never grants Pro.
pub const PLAY_LICENSE_KEY: Option<&str> = option_env!("ATVOPT_PLAY_LICENSE_KEY");

/// How long a previously verified purchase keeps Pro when Google Play cannot be
/// asked (no Play services, no connection). This is also the longest a refund
/// can go unnoticed while Play is unreachable. A successful query always wins:
/// a refunded or revoked purchase drops Pro at the next one.
pub const OFFLINE_GRACE_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// A device clock this far *behind* the last verification is treated as
/// tampered or broken, and the cached purchase is not honored.
pub const CLOCK_SKEW_MS: i64 = 24 * 60 * 60 * 1000;

/// Where this build is distributed, fixed at compile time by
/// `ATVOPT_DISTRIBUTION`. Play builds hide offline license-key entry
/// (Payments policy: in-app digital unlocks go through Play billing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Distribution {
    Play,
    TvSideload,
    Sideload,
}

impl Distribution {
    pub fn from_flag(flag: Option<&str>) -> Self {
        match atv_optimizer_core::engine::tv_companion::CompanionDistribution::from_flag(flag) {
            atv_optimizer_core::engine::tv_companion::CompanionDistribution::Play => Self::Play,
            atv_optimizer_core::engine::tv_companion::CompanionDistribution::TvSideload => {
                Self::TvSideload
            }
            atv_optimizer_core::engine::tv_companion::CompanionDistribution::Sideload => {
                Self::Sideload
            }
        }
    }

    pub fn current() -> Self {
        Self::from_flag(option_env!("ATVOPT_DISTRIBUTION"))
    }

    pub fn to_companion_distribution(
        self,
    ) -> atv_optimizer_core::engine::tv_companion::CompanionDistribution {
        match self {
            Self::Play => atv_optimizer_core::engine::tv_companion::CompanionDistribution::Play,
            Self::TvSideload => {
                atv_optimizer_core::engine::tv_companion::CompanionDistribution::TvSideload
            }
            Self::Sideload => {
                atv_optimizer_core::engine::tv_companion::CompanionDistribution::Sideload
            }
        }
    }

    /// Offline license keys are a sideload/dev unlock only.
    pub fn allows_license_keys(self) -> bool {
        self != Distribution::Play
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PurchaseState {
    Purchased,
    Pending,
    /// Any other value. Never unlocks.
    Other(i64),
}

/// A purchase whose signature verified and whose signed JSON names this app
/// and a product of the kind that was asked for (Pro or tip).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedPurchase {
    pub purchase_token: String,
    pub state: PurchaseState,
    pub acknowledged: bool,
    pub purchase_time_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    SignatureEncoding,
    BadSignature,
    MalformedJson,
    WrongPackage,
    /// Signed and genuine, but for another product. Ignored, not suspicious.
    OtherProduct,
    MissingToken,
}

/// Verifies Play purchase signatures for one package.
#[derive(Clone)]
pub struct PlayVerifier {
    key: RsaPublicKey,
    package_name: String,
}

impl std::fmt::Debug for PlayVerifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlayVerifier")
            .field("package_name", &self.package_name)
            .finish_non_exhaustive()
    }
}

impl PlayVerifier {
    /// Parse Play Console's base64 X.509 SubjectPublicKeyInfo. Whitespace (a key
    /// pasted across lines) is ignored.
    pub fn from_base64(key_b64: &str, package_name: &str) -> Result<Self, String> {
        let compact: String = key_b64.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.is_empty() {
            return Err("Play license key is empty".into());
        }
        let der = base64::engine::general_purpose::STANDARD
            .decode(compact.as_bytes())
            .map_err(|e| format!("Play license key is not valid base64: {e}"))?;
        let key = RsaPublicKey::from_public_key_der(&der)
            .map_err(|e| format!("Play license key is not an RSA public key: {e}"))?;
        Ok(Self {
            key,
            package_name: package_name.to_string(),
        })
    }

    /// Verify a Pro purchase. A purchase counts as Pro when any product it
    /// names unlocks Pro.
    pub fn verify(&self, raw: &RawPurchase) -> Result<VerifiedPurchase, VerifyError> {
        let json = self.signed_json(raw)?;
        if !product_ids(&json).any(is_pro_product) {
            return Err(VerifyError::OtherProduct);
        }
        read_purchase(&json)
    }

    /// Verify a tip purchase. It is a tip only when every product it names is
    /// a tip, so a purchase that also names Pro (or anything else) is never
    /// treated as one, and never consumed.
    pub fn verify_tip(&self, raw: &RawPurchase) -> Result<VerifiedPurchase, VerifyError> {
        let json = self.signed_json(raw)?;
        let mut ids = product_ids(&json).peekable();
        if ids.peek().is_none() || !ids.all(is_tip_product) {
            return Err(VerifyError::OtherProduct);
        }
        read_purchase(&json)
    }

    /// Whether a genuine purchase for this app names `product_id`. A purchase
    /// flow uses it to tell its own result from an unrelated update Play
    /// delivered at the same time (an earlier pending tip clearing, say).
    pub fn names_product(&self, raw: &RawPurchase, product_id: &str) -> bool {
        self.signed_json(raw)
            .is_ok_and(|json| product_ids(&json).any(|id| id == product_id))
    }

    /// Check Play's signature and the package, and only then parse the JSON.
    fn signed_json(&self, raw: &RawPurchase) -> Result<serde_json::Value, VerifyError> {
        let signature: String = raw
            .signature
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let signature = base64::engine::general_purpose::STANDARD
            .decode(signature.as_bytes())
            .map_err(|_| VerifyError::SignatureEncoding)?;
        let digest = Sha1::digest(raw.original_json.as_bytes());
        self.key
            .verify(Pkcs1v15Sign::new::<Sha1>(), &digest, &signature)
            .map_err(|_| VerifyError::BadSignature)?;

        // Only now is the JSON trusted, and only the fields read from it here.
        let json: serde_json::Value =
            serde_json::from_str(&raw.original_json).map_err(|_| VerifyError::MalformedJson)?;
        if json.get("packageName").and_then(|v| v.as_str()) != Some(self.package_name.as_str()) {
            return Err(VerifyError::WrongPackage);
        }
        Ok(json)
    }
}

/// Every product id a signed purchase names: `productId` (older JSON) and the
/// `productIds` list (promo redemptions and newer JSON). Non-strings are
/// skipped.
fn product_ids(json: &serde_json::Value) -> impl Iterator<Item = &str> {
    let single = json.get("productId").and_then(|v| v.as_str());
    let listed = json
        .get("productIds")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str());
    single.into_iter().chain(listed)
}

/// Read the fields the app uses from verified, signed purchase JSON.
fn read_purchase(json: &serde_json::Value) -> Result<VerifiedPurchase, VerifyError> {
    let purchase_token = json
        .get("purchaseToken")
        .and_then(|v| v.as_str())
        .filter(|t| !t.is_empty())
        .ok_or(VerifyError::MissingToken)?
        .to_string();
    // Play's JSON uses 0 = purchased and 4 = pending. A missing state is
    // treated as unknown rather than guessed.
    let state = match json.get("purchaseState").and_then(|v| v.as_i64()) {
        Some(0) => PurchaseState::Purchased,
        Some(4) => PurchaseState::Pending,
        Some(other) => PurchaseState::Other(other),
        None => PurchaseState::Other(-1),
    };
    Ok(VerifiedPurchase {
        purchase_token,
        state,
        acknowledged: json
            .get("acknowledged")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        purchase_time_ms: json
            .get("purchaseTime")
            .and_then(|v| v.as_i64())
            .unwrap_or(0),
    })
}

/// A verified, PURCHASED tip whose purchase token Play may be asked to
/// consume. Only [`reconcile_tips`] makes one, from a purchase that passed
/// [`PlayVerifier::verify_tip`], so no Pro purchase can ever become one: the
/// native consume call takes nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsumableTip {
    token: String,
}

impl ConsumableTip {
    pub fn token(&self) -> &str {
        &self.token
    }
}

/// What a list of purchases says about tips. Nothing in it touches Pro.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TipsReconciled {
    /// Verified, PURCHASED tips to consume now (which also acknowledges them).
    pub consume: Vec<ConsumableTip>,
    /// A verified tip is waiting on payment. It is never consumed until Play
    /// reports it PURCHASED.
    pub pending: bool,
}

/// Find the tips in a list of purchases (an owned-purchase query or a purchase
/// flow). Pro purchases, other products and anything that fails verification
/// are ignored here; the Pro reconciliation reports those.
pub fn reconcile_tips(verifier: &PlayVerifier, purchases: &[RawPurchase]) -> TipsReconciled {
    let mut out = TipsReconciled::default();
    for raw in purchases {
        if let Ok(p) = verifier.verify_tip(raw) {
            match p.state {
                PurchaseState::Purchased => out.consume.push(ConsumableTip {
                    token: p.purchase_token,
                }),
                PurchaseState::Pending => out.pending = true,
                PurchaseState::Other(_) => {}
            }
        }
    }
    out
}

/// The last verified Pro purchase, persisted so Pro survives a restart while
/// Play is briefly unreachable. It holds Play's signed blob, so it is
/// re-verified on every read; editing it only ever makes it invalid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedPurchase {
    pub original_json: String,
    pub signature: String,
    /// When Play last confirmed this purchase (Unix ms).
    pub verified_at_ms: i64,
}

/// The Play entitlement source, as shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PlayState {
    /// This build or device cannot use Play billing.
    Unavailable { reason: String },
    /// Not yet checked with Play this launch, and nothing usable cached.
    Unknown,
    /// Play answered and this account does not own Pro (never bought,
    /// refunded or revoked).
    NotOwned,
    /// Play reports the purchase as pending payment. Not Pro until it completes.
    Pending,
    /// A verified Pro purchase. `cached` means Play could not be asked this
    /// time and a purchase verified within the offline grace window is honored.
    Owned {
        acknowledged: bool,
        verified_at_ms: i64,
        cached: bool,
    },
    /// Play could not be asked and there is no recent verified purchase.
    Error { message: String },
}

impl PlayState {
    pub fn grants_pro(&self) -> bool {
        matches!(self, PlayState::Owned { .. })
    }
}

/// Combine the two independent sources. Neither can revoke the other.
pub fn effective_entitlement(license_pro: bool, play: &PlayState) -> Entitlement {
    if license_pro || play.grants_pro() {
        Entitlement::Pro
    } else {
        Entitlement::Free
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheAction {
    Keep,
    Store(CachedPurchase),
    Clear,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciled {
    pub state: PlayState,
    pub cache: CacheAction,
    /// Verified, granted purchases Play still needs acknowledged (within three
    /// days, or Play refunds them). An account can own more than one Pro
    /// product, so every one is listed. Only ever non-empty alongside `Owned`.
    pub acknowledge: Vec<String>,
    /// Purchases that claimed to be ours but failed verification.
    pub rejected: usize,
}

/// What Play's owned-purchase query produced.
pub enum QueryOutcome<'a> {
    /// The query succeeded: this is the complete owned list for the account.
    Owned(&'a [RawPurchase]),
    /// The query failed; the message is user-facing.
    Failed(String),
}

/// Honor a cached purchase only if it still verifies, is PURCHASED and was
/// confirmed by Play within the grace window of a sane clock.
pub fn cached_owned_state(
    verifier: &PlayVerifier,
    cache: &CachedPurchase,
    now_ms: i64,
) -> Option<PlayState> {
    if now_ms < cache.verified_at_ms - CLOCK_SKEW_MS
        || now_ms - cache.verified_at_ms > OFFLINE_GRACE_MS
    {
        return None;
    }
    let raw = RawPurchase {
        original_json: cache.original_json.clone(),
        signature: cache.signature.clone(),
    };
    match verifier.verify(&raw) {
        Ok(p) if p.state == PurchaseState::Purchased => Some(PlayState::Owned {
            acknowledged: p.acknowledged,
            verified_at_ms: cache.verified_at_ms,
            cached: true,
        }),
        _ => None,
    }
}

/// Fold one owned-purchase query into the Play source. A failed query never
/// grants anything new; it can only keep a recent verified purchase.
pub fn reconcile(
    verifier: &PlayVerifier,
    previous: Option<&CachedPurchase>,
    outcome: QueryOutcome<'_>,
    now_ms: i64,
) -> Reconciled {
    match outcome {
        QueryOutcome::Owned(purchases) => reconcile_purchases(verifier, purchases, now_ms, true),
        QueryOutcome::Failed(message) => {
            let state = previous
                .and_then(|cache| cached_owned_state(verifier, cache, now_ms))
                .unwrap_or(PlayState::Error { message });
            Reconciled {
                state,
                cache: CacheAction::Keep,
                acknowledge: Vec::new(),
                rejected: 0,
            }
        }
    }
}

/// Fold purchases from a purchase flow (`onPurchasesUpdated`). Unlike a
/// query, this list is not the complete owned set, so it returns `None` when
/// it says nothing about Pro and the caller should run a full query.
pub fn reconcile_flow(
    verifier: &PlayVerifier,
    purchases: &[RawPurchase],
    now_ms: i64,
) -> Option<Reconciled> {
    let result = reconcile_purchases(verifier, purchases, now_ms, false);
    match result.state {
        PlayState::Owned { .. } | PlayState::Pending | PlayState::Error { .. } => Some(result),
        _ => None,
    }
}

fn reconcile_purchases(
    verifier: &PlayVerifier,
    purchases: &[RawPurchase],
    now_ms: i64,
    complete: bool,
) -> Reconciled {
    let mut rejected = 0;
    let mut owned: Option<&RawPurchase> = None;
    let mut unacknowledged = Vec::new();
    let mut pending = false;
    for raw in purchases {
        match verifier.verify(raw) {
            Ok(p) => match p.state {
                PurchaseState::Purchased => {
                    owned.get_or_insert(raw);
                    if !p.acknowledged {
                        unacknowledged.push(p.purchase_token);
                    }
                }
                PurchaseState::Pending => pending = true,
                PurchaseState::Other(_) => {}
            },
            Err(VerifyError::OtherProduct) => {}
            Err(_) => rejected += 1,
        }
    }
    if let Some(raw) = owned {
        return Reconciled {
            state: PlayState::Owned {
                acknowledged: unacknowledged.is_empty(),
                verified_at_ms: now_ms,
                cached: false,
            },
            cache: CacheAction::Store(CachedPurchase {
                original_json: raw.original_json.clone(),
                signature: raw.signature.clone(),
                verified_at_ms: now_ms,
            }),
            acknowledge: unacknowledged,
            rejected,
        };
    }
    let clear = if complete {
        CacheAction::Clear
    } else {
        CacheAction::Keep
    };
    let state = if pending {
        PlayState::Pending
    } else if rejected > 0 {
        PlayState::Error {
            message: "Google Play returned a purchase this app could not verify, so Pro was not unlocked. Contact support if you were charged.".into(),
        }
    } else {
        PlayState::NotOwned
    };
    Reconciled {
        state,
        cache: clear,
        acknowledge: Vec::new(),
        rejected,
    }
}

/// Play's debug message when `startConnection` runs while an earlier attempt
/// is still connecting. It comes with DEVELOPER_ERROR, but it means Play was
/// slow, not that this install can't buy.
const STILL_CONNECTING: &str = "already in the process of connecting";

const UNREACHABLE_MESSAGE: &str =
    "Couldn't reach Google Play. Check your connection and try again.";

/// User-facing text for a Play `BillingResponseCode` that is not success.
pub fn response_message(code: i32, debug_message: &str) -> String {
    let base = match code {
        response_code::USER_CANCELED => "Purchase canceled.",
        response_code::SERVICE_UNAVAILABLE
        | response_code::NETWORK_ERROR
        | response_code::SERVICE_TIMEOUT
        | response_code::SERVICE_DISCONNECTED => UNREACHABLE_MESSAGE,
        response_code::DEVELOPER_ERROR if debug_message.contains(STILL_CONNECTING) => {
            UNREACHABLE_MESSAGE
        }
        response_code::BILLING_UNAVAILABLE => {
            "Google Play purchases aren't available on this phone or account."
        }
        response_code::ITEM_UNAVAILABLE => "ATV Optimizer Pro isn't available to buy right now.",
        response_code::DEVELOPER_ERROR => {
            "This copy of the app can't make purchases. Install it from Google Play."
        }
        response_code::FEATURE_NOT_SUPPORTED => {
            "This version of Google Play doesn't support purchases."
        }
        response_code::ITEM_ALREADY_OWNED => {
            "Google Play has this purchase on your account. Tap Restore purchases."
        }
        response_code::ITEM_NOT_OWNED => "Google Play says this account doesn't own Pro.",
        _ => "Google Play reported an error. Try again.",
    };
    tracing::debug!(code, debug_message, "billing response");
    base.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKAGE: &str = "com.atvoptimizer.mobile";
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    const NOW: i64 = 1_761_900_000_000;

    #[derive(Deserialize)]
    struct Vector {
        original_json: String,
        signature: String,
    }

    #[derive(Deserialize)]
    struct Vectors {
        play_public_key: String,
        other_public_key: String,
        purchases: std::collections::HashMap<String, Vector>,
        purchased_signed_by_other_key: String,
    }

    fn vectors() -> Vectors {
        serde_json::from_str(include_str!("../test-fixtures/play-billing-vectors.json"))
            .expect("vectors parse")
    }

    fn verifier() -> PlayVerifier {
        PlayVerifier::from_base64(&vectors().play_public_key, PACKAGE).expect("test key")
    }

    fn raw(name: &str) -> RawPurchase {
        let v = &vectors().purchases[name];
        RawPurchase {
            original_json: v.original_json.clone(),
            signature: v.signature.clone(),
        }
    }

    #[test]
    fn genuine_purchase_verifies_and_reads_signed_fields() {
        let p = verifier().verify(&raw("purchased")).expect("verifies");
        assert_eq!(p.state, PurchaseState::Purchased);
        assert_eq!(p.purchase_token, "tok-purchased-1");
        assert!(!p.acknowledged);
        assert_eq!(p.purchase_time_ms, 1_761_900_000_000);
    }

    #[test]
    fn key_with_line_breaks_still_parses() {
        let key = vectors().play_public_key;
        let wrapped: String = key
            .as_bytes()
            .chunks(64)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(PlayVerifier::from_base64(&wrapped, PACKAGE).is_ok());
    }

    #[test]
    fn bad_keys_are_rejected() {
        assert!(PlayVerifier::from_base64("", PACKAGE).is_err());
        assert!(PlayVerifier::from_base64("not base64 !!", PACKAGE).is_err());
        assert!(PlayVerifier::from_base64("AAAA", PACKAGE).is_err());
    }

    #[test]
    fn tampered_json_fails_signature() {
        let mut p = raw("purchased");
        p.original_json = p.original_json.replace("tok-purchased-1", "tok-forged-1");
        assert_eq!(verifier().verify(&p), Err(VerifyError::BadSignature));
        let mut pending_to_purchased = raw("pending");
        pending_to_purchased.original_json = pending_to_purchased
            .original_json
            .replace("\"purchaseState\":4", "\"purchaseState\":0");
        assert_eq!(
            verifier().verify(&pending_to_purchased),
            Err(VerifyError::BadSignature)
        );
    }

    #[test]
    fn signature_from_another_key_fails() {
        let mut p = raw("purchased");
        p.signature = vectors().purchased_signed_by_other_key;
        assert_eq!(verifier().verify(&p), Err(VerifyError::BadSignature));
        let other = PlayVerifier::from_base64(&vectors().other_public_key, PACKAGE).unwrap();
        assert_eq!(
            other.verify(&raw("purchased")),
            Err(VerifyError::BadSignature)
        );
    }

    #[test]
    fn garbage_signature_is_rejected() {
        let mut p = raw("purchased");
        p.signature = "%%%".into();
        assert_eq!(verifier().verify(&p), Err(VerifyError::SignatureEncoding));
        p.signature = String::new();
        assert_eq!(verifier().verify(&p), Err(VerifyError::BadSignature));
    }

    #[test]
    fn genuine_purchase_for_another_package_is_rejected() {
        assert_eq!(
            verifier().verify(&raw("otherpkg")),
            Err(VerifyError::WrongPackage)
        );
    }

    #[test]
    fn genuine_purchase_of_another_product_is_ignored() {
        assert_eq!(
            verifier().verify(&raw("otherproduct")),
            Err(VerifyError::OtherProduct)
        );
        let r = reconcile(
            &verifier(),
            None,
            QueryOutcome::Owned(&[raw("otherproduct")]),
            NOW,
        );
        assert_eq!(r.state, PlayState::NotOwned);
        assert_eq!(r.rejected, 0);
    }

    #[test]
    fn promo_redemption_without_order_id_uses_product_ids_list() {
        let p = verifier().verify(&raw("promo")).expect("promo verifies");
        assert_eq!(p.state, PurchaseState::Purchased);
        assert!(p.acknowledged);
        let r = reconcile(&verifier(), None, QueryOutcome::Owned(&[raw("promo")]), NOW);
        assert!(r.state.grants_pro());
        assert!(r.acknowledge.is_empty());
    }

    #[derive(Deserialize)]
    struct TierVectors {
        play_public_key: String,
        purchases: std::collections::HashMap<String, Vector>,
    }

    fn tier_vectors() -> TierVectors {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../test-fixtures/play-billing-vectors.json"))
                .expect("vectors parse");
        serde_json::from_value(all["support_tiers"].clone()).expect("tier vectors parse")
    }

    fn tier(name: &str) -> (PlayVerifier, RawPurchase) {
        let t = tier_vectors();
        let v = &t.purchases[name];
        (
            PlayVerifier::from_base64(&t.play_public_key, PACKAGE).unwrap(),
            RawPurchase {
                original_json: v.original_json.clone(),
                signature: v.signature.clone(),
            },
        )
    }

    #[test]
    fn support_tiers_unlock_the_same_pro() {
        let (v, raw) = tier("support_1");
        let r = reconcile(&v, None, QueryOutcome::Owned(&[raw]), NOW);
        assert!(r.state.grants_pro());
        assert_eq!(r.acknowledge, vec!["tok-support-1"]);

        let (v, raw) = tier("support_2_listed");
        let p = v.verify(&raw).expect("listed tier verifies");
        assert_eq!(p.state, PurchaseState::Purchased);
        let r = reconcile(&v, None, QueryOutcome::Owned(&[raw]), NOW);
        assert!(r.state.grants_pro());
        assert!(r.acknowledge.is_empty());
    }

    #[test]
    fn every_unacknowledged_pro_purchase_is_acknowledged_not_just_the_first() {
        let (v, acked) = tier("support_2_listed");
        let (_, unacked) = tier("support_1");
        let r = reconcile(&v, None, QueryOutcome::Owned(&[acked, unacked]), NOW);
        assert!(r.state.grants_pro());
        assert_eq!(r.acknowledge, vec!["tok-support-1"]);
        assert!(matches!(
            r.state,
            PlayState::Owned {
                acknowledged: false,
                ..
            }
        ));
    }

    #[test]
    fn a_lookalike_product_id_is_not_a_tier() {
        let (v, raw) = tier("lookalike");
        assert_eq!(v.verify(&raw), Err(VerifyError::OtherProduct));
        assert!(!is_pro_product("atvopt_pro_support_3"));
        assert!(!is_pro_product(""));
        for id in PRO_PRODUCT_IDS {
            assert!(is_pro_product(id));
        }
    }

    fn tip_vectors() -> TierVectors {
        let all: serde_json::Value =
            serde_json::from_str(include_str!("../test-fixtures/play-billing-vectors.json"))
                .expect("vectors parse");
        serde_json::from_value(all["tips"].clone()).expect("tip vectors parse")
    }

    fn tip_verifier() -> PlayVerifier {
        PlayVerifier::from_base64(&tip_vectors().play_public_key, PACKAGE).unwrap()
    }

    fn tip(name: &str) -> RawPurchase {
        let t = tip_vectors();
        let v = &t.purchases[name];
        RawPurchase {
            original_json: v.original_json.clone(),
            signature: v.signature.clone(),
        }
    }

    fn tokens(r: &TipsReconciled) -> Vec<&str> {
        r.consume.iter().map(ConsumableTip::token).collect()
    }

    #[test]
    fn tip_and_pro_product_lists_never_overlap() {
        for id in TIP_PRODUCT_IDS {
            assert!(is_tip_product(id));
            assert!(!is_pro_product(id), "{id} must never unlock Pro");
        }
        for id in PRO_PRODUCT_IDS {
            assert!(!is_tip_product(id), "{id} must never be consumed as a tip");
        }
        assert!(!is_tip_product("atvopt_tip_3"));
        assert!(!is_tip_product(""));
    }

    #[test]
    fn a_verified_tip_grants_no_pro_and_is_consumed() {
        let v = tip_verifier();
        let p = v.verify_tip(&tip("tip_purchased")).expect("tip verifies");
        assert_eq!(p.state, PurchaseState::Purchased);
        assert_eq!(
            v.verify(&tip("tip_purchased")),
            Err(VerifyError::OtherProduct)
        );
        let r = reconcile(&v, None, QueryOutcome::Owned(&[tip("tip_purchased")]), NOW);
        assert_eq!(r.state, PlayState::NotOwned);
        assert_eq!(r.rejected, 0);
        assert!(
            r.acknowledge.is_empty(),
            "a tip is consumed, never acknowledged as Pro"
        );
        assert_eq!(effective_entitlement(false, &r.state), Entitlement::Free);
        assert!(reconcile_flow(&v, &[tip("tip_purchased")], NOW).is_none());
        let tips = reconcile_tips(&v, &[tip("tip_purchased"), tip("tip_listed")]);
        assert_eq!(tokens(&tips), vec!["tok-tip-5", "tok-tip-20"]);
        assert!(!tips.pending);
    }

    #[test]
    fn a_pending_tip_is_never_consumed() {
        let v = tip_verifier();
        let tips = reconcile_tips(&v, &[tip("tip_pending")]);
        assert!(tips.consume.is_empty());
        assert!(tips.pending);
        let r = reconcile(&v, None, QueryOutcome::Owned(&[tip("tip_pending")]), NOW);
        assert_eq!(
            r.state,
            PlayState::NotOwned,
            "a pending tip is not a pending Pro"
        );
    }

    #[test]
    fn no_pro_purchase_is_ever_consumed() {
        let v = tip_verifier();
        let pro = [
            tip("pro_purchased"),
            tip("support_1_unacked"),
            tip("pro_and_tip"),
        ];
        assert!(reconcile_tips(&v, &pro).consume.is_empty());
        for raw in &pro {
            assert_eq!(v.verify_tip(raw), Err(VerifyError::OtherProduct));
            assert!(v.verify(raw).is_ok(), "still Pro");
        }
        // A purchase naming Pro and a tip together is Pro, kept and acknowledged.
        let r = reconcile(&v, None, QueryOutcome::Owned(&[tip("pro_and_tip")]), NOW);
        assert!(r.state.grants_pro());
        assert_eq!(r.acknowledge, vec!["tok-pro-and-tip"]);
        // The original vectors: no Pro purchase (standard, promo, tiers) is a tip.
        let base = verifier();
        for name in ["purchased", "acked", "pending", "promo"] {
            assert!(reconcile_tips(&base, &[raw(name)]).consume.is_empty());
        }
        let (tv, support) = tier("support_1");
        assert!(reconcile_tips(&tv, &[support]).consume.is_empty());
    }

    #[test]
    fn tips_beside_pro_leave_pro_exactly_as_it_was() {
        let v = tip_verifier();
        let with_tips = [
            tip("tip_purchased"),
            tip("support_1_unacked"),
            tip("tip_pending"),
            tip("pro_purchased"),
        ];
        let r = reconcile(&v, None, QueryOutcome::Owned(&with_tips), NOW);
        let alone = reconcile(
            &v,
            None,
            QueryOutcome::Owned(&[tip("support_1_unacked"), tip("pro_purchased")]),
            NOW,
        );
        assert_eq!(r, alone);
        assert!(r.state.grants_pro());
        assert_eq!(r.acknowledge, vec!["tok-support-with-tips"]);
        let tips = reconcile_tips(&v, &with_tips);
        assert_eq!(tokens(&tips), vec!["tok-tip-5"]);
        assert!(tips.pending);
    }

    #[test]
    fn names_product_matches_only_genuine_purchases_of_that_product() {
        let v = tip_verifier();
        assert!(v.names_product(&tip("tip_purchased"), "atvopt_tip_5"));
        assert!(v.names_product(&tip("tip_listed"), "atvopt_tip_20"));
        assert!(!v.names_product(&tip("tip_purchased"), "atvopt_tip_2"));
        assert!(v.names_product(&tip("pro_and_tip"), "atvopt_tip_2"));
        assert!(!v.names_product(&tip("tip_otherpkg"), "atvopt_tip_10"));
        let mut forged = tip("tip_purchased");
        forged.original_json = forged.original_json.replace("tok-tip-5", "tok-forged");
        assert!(!v.names_product(&forged, "atvopt_tip_5"));
    }

    #[test]
    fn untrusted_or_foreign_tips_are_not_consumed() {
        let v = tip_verifier();
        assert_eq!(
            v.verify_tip(&tip("tip_otherpkg")),
            Err(VerifyError::WrongPackage)
        );
        assert_eq!(
            v.verify_tip(&tip("tip_lookalike")),
            Err(VerifyError::OtherProduct)
        );
        let mut forged = tip("tip_purchased");
        forged.original_json = forged.original_json.replace("tok-tip-5", "tok-forged");
        assert_eq!(v.verify_tip(&forged), Err(VerifyError::BadSignature));
        // Signed by another key: the original vectors' key never verifies a tip.
        assert!(verifier().verify_tip(&tip("tip_purchased")).is_err());
        let tips = reconcile_tips(
            &v,
            &[
                tip("tip_otherpkg"),
                tip("tip_lookalike"),
                forged,
                raw("otherproduct"),
            ],
        );
        assert_eq!(tips, TipsReconciled::default());
    }

    #[test]
    fn purchased_grants_pro_caches_and_asks_for_acknowledgment() {
        let r = reconcile(
            &verifier(),
            None,
            QueryOutcome::Owned(&[raw("purchased")]),
            NOW,
        );
        assert_eq!(
            r.state,
            PlayState::Owned {
                acknowledged: false,
                verified_at_ms: NOW,
                cached: false
            }
        );
        assert_eq!(r.acknowledge, vec!["tok-purchased-1"]);
        assert!(matches!(r.cache, CacheAction::Store(ref c) if c.verified_at_ms == NOW));
        assert_eq!(effective_entitlement(false, &r.state), Entitlement::Pro);
    }

    #[test]
    fn acknowledged_purchase_is_not_acknowledged_again() {
        let r = reconcile(&verifier(), None, QueryOutcome::Owned(&[raw("acked")]), NOW);
        assert!(r.state.grants_pro());
        assert!(r.acknowledge.is_empty());
    }

    #[test]
    fn pending_is_free_and_never_acknowledged() {
        let r = reconcile(
            &verifier(),
            None,
            QueryOutcome::Owned(&[raw("pending")]),
            NOW,
        );
        assert_eq!(r.state, PlayState::Pending);
        assert!(r.acknowledge.is_empty());
        assert_eq!(r.cache, CacheAction::Clear);
        assert_eq!(effective_entitlement(false, &r.state), Entitlement::Free);
    }

    #[test]
    fn refund_or_revocation_drops_play_pro_and_clears_cache() {
        let first = reconcile(&verifier(), None, QueryOutcome::Owned(&[raw("acked")]), NOW);
        let CacheAction::Store(cache) = first.cache else {
            panic!("expected cache")
        };
        // Play no longer lists the purchase once it is refunded or revoked.
        let after = reconcile(
            &verifier(),
            Some(&cache),
            QueryOutcome::Owned(&[]),
            NOW + DAY_MS,
        );
        assert_eq!(after.state, PlayState::NotOwned);
        assert_eq!(after.cache, CacheAction::Clear);
        assert_eq!(
            effective_entitlement(false, &after.state),
            Entitlement::Free
        );
    }

    #[test]
    fn refund_keeps_an_independent_license_key() {
        let after = reconcile(&verifier(), None, QueryOutcome::Owned(&[]), NOW);
        assert_eq!(effective_entitlement(true, &after.state), Entitlement::Pro);
    }

    #[test]
    fn unverifiable_purchase_never_unlocks() {
        let mut forged = raw("purchased");
        forged.signature = vectors().purchased_signed_by_other_key;
        let r = reconcile(&verifier(), None, QueryOutcome::Owned(&[forged]), NOW);
        assert!(matches!(r.state, PlayState::Error { .. }));
        assert_eq!(r.rejected, 1);
        assert!(r.acknowledge.is_empty());
        assert_eq!(r.cache, CacheAction::Clear);
        assert_eq!(effective_entitlement(false, &r.state), Entitlement::Free);
    }

    #[test]
    fn query_error_without_cache_is_free() {
        let r = reconcile(
            &verifier(),
            None,
            QueryOutcome::Failed("offline".into()),
            NOW,
        );
        assert_eq!(
            r.state,
            PlayState::Error {
                message: "offline".into()
            }
        );
        assert_eq!(effective_entitlement(false, &r.state), Entitlement::Free);
    }

    fn cache_of(name: &str, verified_at_ms: i64) -> CachedPurchase {
        let r = raw(name);
        CachedPurchase {
            original_json: r.original_json,
            signature: r.signature,
            verified_at_ms,
        }
    }

    #[test]
    fn query_error_keeps_a_recent_verified_purchase_within_grace() {
        let cache = cache_of("acked", NOW);
        let r = reconcile(
            &verifier(),
            Some(&cache),
            QueryOutcome::Failed("offline".into()),
            NOW + 6 * DAY_MS,
        );
        assert_eq!(
            r.state,
            PlayState::Owned {
                acknowledged: true,
                verified_at_ms: NOW,
                cached: true
            }
        );
        assert_eq!(r.cache, CacheAction::Keep);
    }

    #[test]
    fn query_error_after_grace_is_free() {
        let cache = cache_of("acked", NOW);
        let r = reconcile(
            &verifier(),
            Some(&cache),
            QueryOutcome::Failed("offline".into()),
            NOW + OFFLINE_GRACE_MS + 1,
        );
        assert!(!r.state.grants_pro());
    }

    #[test]
    fn clock_set_far_back_does_not_extend_grace() {
        let cache = cache_of("acked", NOW);
        assert_eq!(
            cached_owned_state(&verifier(), &cache, NOW - 2 * DAY_MS),
            None
        );
        assert!(cached_owned_state(&verifier(), &cache, NOW - DAY_MS / 2).is_some());
    }

    #[test]
    fn edited_cache_is_not_honored() {
        let mut cache = cache_of("acked", NOW);
        cache.original_json = cache.original_json.replace("tok-purchased-1", "tok-x");
        assert_eq!(cached_owned_state(&verifier(), &cache, NOW), None);
        let pending = cache_of("pending", NOW);
        assert_eq!(cached_owned_state(&verifier(), &pending, NOW), None);
    }

    #[test]
    fn purchase_flow_result_only_speaks_for_what_it_contains() {
        let v = verifier();
        assert!(reconcile_flow(&v, &[], NOW).is_none());
        assert!(reconcile_flow(&v, &[raw("otherproduct")], NOW).is_none());
        let pending = reconcile_flow(&v, &[raw("pending")], NOW).unwrap();
        assert_eq!(pending.state, PlayState::Pending);
        assert_eq!(pending.cache, CacheAction::Keep);
        let bought = reconcile_flow(&v, &[raw("purchased")], NOW).unwrap();
        assert!(bought.state.grants_pro());
        assert_eq!(bought.acknowledge, vec!["tok-purchased-1"]);
    }

    #[test]
    fn owned_wins_over_a_pending_second_purchase() {
        let r = reconcile(
            &verifier(),
            None,
            QueryOutcome::Owned(&[raw("pending"), raw("acked")]),
            NOW,
        );
        assert!(r.state.grants_pro());
    }

    #[test]
    fn distribution_flag_parsing() {
        assert_eq!(Distribution::from_flag(Some("play")), Distribution::Play);
        assert_eq!(Distribution::from_flag(Some(" PLAY ")), Distribution::Play);
        assert_eq!(
            Distribution::from_flag(Some("tv-sideload")),
            Distribution::TvSideload
        );
        assert_eq!(
            Distribution::from_flag(Some("tv_sideload")),
            Distribution::TvSideload
        );
        assert_eq!(
            Distribution::from_flag(Some("sideload")),
            Distribution::Sideload
        );
        assert_eq!(Distribution::from_flag(None), Distribution::Sideload);
        assert!(!Distribution::Play.allows_license_keys());
        assert!(Distribution::TvSideload.allows_license_keys());
        assert!(Distribution::Sideload.allows_license_keys());
    }

    #[test]
    fn cancel_is_quiet_and_errors_are_user_facing() {
        assert_eq!(
            response_message(response_code::USER_CANCELED, ""),
            "Purchase canceled."
        );
        assert!(response_message(response_code::NETWORK_ERROR, "x").contains("Couldn't reach"));
        assert!(response_message(999, "").contains("Try again"));
    }

    #[test]
    fn a_connection_still_in_progress_is_not_a_broken_install() {
        // Play Billing 9.1.0's exact text for a second startConnection.
        let still_connecting = "Client is already in the process of connecting to billing service.";
        assert_eq!(
            response_message(response_code::DEVELOPER_ERROR, still_connecting),
            UNREACHABLE_MESSAGE
        );
        assert!(response_message(response_code::DEVELOPER_ERROR, "")
            .contains("Install it from Google Play"));
        assert!(response_message(
            response_code::DEVELOPER_ERROR,
            "Client was already closed and can't be reused. Please create another instance."
        )
        .contains("Install it from Google Play"));
    }
}
