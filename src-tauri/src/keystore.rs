//! v4.3：Android Keystore 加密。
//!
//! API Key 不落明文：在 AndroidKeyStore 中生成/读取 AES-256-GCM 密钥，
//! 密文格式为 `12 字节 IV + ciphertext`，再由上层做 base64 与前缀标记。
//! 任何一步失败都返回 Err，由调用方降级为明文，保证配置仍可保存。

use jni::{
    objects::{JByteArray, JObject, JValue},
    JavaVM,
};

/// Keystore 中的密钥别名（固定，升级不会换钥）
const KEY_ALIAS: &str = "novel-workshop-config-key";
/// GCM 推荐 IV 长度
const IV_LEN: usize = 12;
const CIPHER_ENCRYPT_MODE: i32 = 1;
const CIPHER_DECRYPT_MODE: i32 = 2;
/// KeyProperties.PURPOSE_ENCRYPT | PURPOSE_DECRYPT
const KEY_PURPOSE_ENCRYPT_DECRYPT: i32 = 1 | 2;

fn fail(_: impl std::fmt::Display) -> String {
    // 不把底层信息（可能包含密钥材料）带出去
    "Keystore 操作失败".to_string()
}

fn jstring_to_object(s: jni::objects::JString<'_>) -> JObject<'_> {
    JObject::from(s)
}

/// 读取密钥；不存在则生成一个 AES-256-GCM 密钥
fn get_or_create_key<'local>(
    env: &mut jni::JNIEnv<'local>,
    alias: &JObject<'local>,
) -> Result<JObject<'local>, String> {
    let ks_class = env.find_class("java/security/KeyStore").map_err(fail)?;
    let provider = jstring_to_object(env.new_string("AndroidKeyStore").map_err(fail)?);
    let ks = env
        .call_static_method(
            &ks_class,
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/KeyStore;",
            &[JValue::Object(&provider)],
        )
        .map_err(fail)?
        .l()
        .map_err(fail)?;

    let null = JObject::null();
    env.call_method(
        &ks,
        "load",
        "(Ljava/security/KeyStore$LoadStoreParameter;)V",
        &[JValue::Object(&null)],
    )
    .map_err(fail)?;

    let exists = env
        .call_method(
            &ks,
            "containsAlias",
            "(Ljava/lang/String;)Z",
            &[JValue::Object(alias)],
        )
        .map_err(fail)?
        .z()
        .map_err(fail)?;
    if exists {
        return env
            .call_method(
                &ks,
                "getKey",
                "(Ljava/lang/String;[C)Ljava/security/Key;",
                &[JValue::Object(alias), JValue::Object(&null)],
            )
            .map_err(fail)?
            .l()
            .map_err(fail);
    }

    // KeyGenerator.getInstance("AES", "AndroidKeyStore")
    let kg_class = env.find_class("javax/crypto/KeyGenerator").map_err(fail)?;
    let aes = jstring_to_object(env.new_string("AES").map_err(fail)?);
    let ks_provider = jstring_to_object(env.new_string("AndroidKeyStore").map_err(fail)?);
    let kg = env
        .call_static_method(
            &kg_class,
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
            &[JValue::Object(&aes), JValue::Object(&ks_provider)],
        )
        .map_err(fail)?
        .l()
        .map_err(fail)?;

    // KeyGenParameterSpec.Builder(alias, PURPOSE_ENCRYPT | PURPOSE_DECRYPT)
    let builder_class = env
        .find_class("android/security/keystore/KeyGenParameterSpec$Builder")
        .map_err(fail)?;
    let builder = env
        .new_object(
            &builder_class,
            "(Ljava/lang/String;I)V",
            &[JValue::Object(alias), JValue::Int(KEY_PURPOSE_ENCRYPT_DECRYPT)],
        )
        .map_err(fail)?;

    let builder = set_string_array(env, &builder, "setBlockModes", "GCM")?;
    let builder = set_string_array(env, &builder, "setEncryptionPaddings", "NoPadding")?;
    let builder = env
        .call_method(
            &builder,
            "setKeySize",
            "(I)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
            &[JValue::Int(256)],
        )
        .map_err(fail)?
        .l()
        .map_err(fail)?;
    let spec = env
        .call_method(
            &builder,
            "build",
            "()Landroid/security/keystore/KeyGenParameterSpec;",
            &[],
        )
        .map_err(fail)?
        .l()
        .map_err(fail)?;

    env.call_method(
        &kg,
        "init",
        "(Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[JValue::Object(&spec)],
    )
    .map_err(fail)?;
    env.call_method(&kg, "generateKey", "()Ljavax/crypto/SecretKey;", &[])
        .map_err(fail)?
        .l()
        .map_err(fail)
}

fn set_string_array<'local>(
    env: &mut jni::JNIEnv<'local>,
    builder: &JObject<'local>,
    method: &str,
    value: &str,
) -> Result<JObject<'local>, String> {
    let value = jstring_to_object(env.new_string(value).map_err(fail)?);
    let arr = env
        .new_object_array(1, "java/lang/String", JObject::null())
        .map_err(fail)?;
    env.set_object_array_element(&arr, 0, &value).map_err(fail)?;
    let arr_obj = JObject::from(arr);
    env.call_method(
        builder,
        method,
        "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;",
        &[JValue::Object(&arr_obj)],
    )
    .map_err(fail)?
    .l()
    .map_err(fail)
}

fn get_cipher<'local>(env: &mut jni::JNIEnv<'local>) -> Result<JObject<'local>, String> {
    let cipher_class = env.find_class("javax/crypto/Cipher").map_err(fail)?;
    let transform = jstring_to_object(env.new_string("AES/GCM/NoPadding").map_err(fail)?);
    env.call_static_method(
        &cipher_class,
        "getInstance",
        "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
        &[JValue::Object(&transform)],
    )
    .map_err(fail)?
    .l()
    .map_err(fail)
}

fn with_env<T>(f: impl FnOnce(&mut jni::JNIEnv<'_>) -> Result<T, String>) -> Result<T, String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.map_err(fail)?;
    let mut env = vm.attach_current_thread().map_err(fail)?;
    f(&mut env)
}

/// 加密：返回 ` IV || ciphertext`
pub fn encrypt(plain: &[u8]) -> Result<Vec<u8>, String> {
    with_env(|env| {
        let alias = jstring_to_object(env.new_string(KEY_ALIAS).map_err(fail)?);
        let key = get_or_create_key(env, &alias)?;
        let cipher = get_cipher(env)?;
        env.call_method(
            &cipher,
            "init",
            "(ILjava/security/Key;)V",
            &[JValue::Int(CIPHER_ENCRYPT_MODE), JValue::Object(&key)],
        )
        .map_err(fail)?;

        let iv_obj = env
            .call_method(&cipher, "getIV", "()[B", &[])
            .map_err(fail)?
            .l()
            .map_err(fail)?;
        let iv = env.convert_byte_array(JByteArray::from(iv_obj)).map_err(fail)?;
        if iv.len() != IV_LEN {
            return Err("Keystore IV 长度异常".into());
        }

        let input = env.byte_array_from_slice(plain).map_err(fail)?;
        let out_obj = env
            .call_method(
                &cipher,
                "doFinal",
                "([B)[B",
                &[JValue::Object(&JObject::from(input))],
            )
            .map_err(fail)?
            .l()
            .map_err(fail)?;
        let ciphertext = env.convert_byte_array(JByteArray::from(out_obj)).map_err(fail)?;

        let mut blob = Vec::with_capacity(IV_LEN + ciphertext.len());
        blob.extend_from_slice(&iv);
        blob.extend_from_slice(&ciphertext);
        Ok(blob)
    })
}

/// 解密：入参为 `IV || ciphertext`
pub fn decrypt(blob: &[u8]) -> Result<Vec<u8>, String> {
    if blob.len() <= IV_LEN {
        return Err("Keystore 密文长度异常".into());
    }
    with_env(|env| {
        let alias = jstring_to_object(env.new_string(KEY_ALIAS).map_err(fail)?);
        let key = get_or_create_key(env, &alias)?;
        let cipher = get_cipher(env)?;

        let iv = env.byte_array_from_slice(&blob[..IV_LEN]).map_err(fail)?;
        let spec_class = env
            .find_class("javax/crypto/spec/GCMParameterSpec")
            .map_err(fail)?;
        let spec = env
            .new_object(
                &spec_class,
                "(I[B)V",
                &[JValue::Int(128), JValue::Object(&JObject::from(iv))],
            )
            .map_err(fail)?;

        env.call_method(
            &cipher,
            "init",
            "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
            &[
                JValue::Int(CIPHER_DECRYPT_MODE),
                JValue::Object(&key),
                JValue::Object(&spec),
            ],
        )
        .map_err(fail)?;

        let input = env.byte_array_from_slice(&blob[IV_LEN..]).map_err(fail)?;
        let out_obj = env
            .call_method(
                &cipher,
                "doFinal",
                "([B)[B",
                &[JValue::Object(&JObject::from(input))],
            )
            .map_err(fail)?
            .l()
            .map_err(fail)?;
        env.convert_byte_array(JByteArray::from(out_obj)).map_err(fail)
    })
}
