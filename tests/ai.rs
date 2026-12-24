//! The AI SDK is configured but no feature uses it yet: the app must work without any provider key.
use laravel::ai::{self, AnonymousAgent};
use laravel::config::ai::Ai;
use laravel::testing::prelude::*;

#[laravel::test]
async fn default_providers_are_registered(_app: Application) {
    let config = laravel::config();
    let ai = config.section::<Ai>();

    for name in [
        &ai.default,
        &ai.default_embeddings,
        &ai.default_classification,
        &ai.default_images,
        &ai.default_audio,
        &ai.default_transcription,
    ] {
        assert!(ai.providers.contains_key(name), "{name} is not a registered provider");
    }
}

#[laravel::test]
async fn prompts_can_be_faked_without_a_provider_key(_app: Application) {
    let fake = ai::fake().reply::<AnonymousAgent>("Tóm tắt.").prevent_stray_prompts();

    let response = ai::prompt("Tóm tắt tài liệu này.").await.unwrap();

    assert_eq!(response.output, "Tóm tắt.");
    fake.assert_prompted::<AnonymousAgent>(|prompt| prompt.text().contains("tài liệu"));
    assert!(ai::prompt("Ngoài kịch bản.").await.is_err());
}
