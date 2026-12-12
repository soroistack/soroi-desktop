// Runs in the page (main world) on https sites after the person turns on passkeys. It only
// forwards navigator.credentials.create/get for passkeys to Secrets. It reads nothing else on
// the page. Anything Secrets does not answer goes to the browser's own passkey dialog.
(() => {
  const credentials = navigator.credentials;
  if (!credentials || typeof PublicKeyCredential === "undefined") return;
  const nativeCreate = credentials.create.bind(credentials);
  const nativeGet = credentials.get.bind(credentials);
  const TAG = "soroi-secrets-passkey";
  const pending = new Map();
  let next = 0;

  const bytes = (source) =>
    source instanceof ArrayBuffer
      ? new Uint8Array(source)
      : new Uint8Array(source.buffer, source.byteOffset, source.byteLength);

  const b64 = (source) => {
    let text = "";
    for (const b of bytes(source)) text += String.fromCharCode(b);
    return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };

  const unb64 = (text) => {
    const raw = atob(text.replace(/-/g, "+").replace(/_/g, "/"));
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
    return out.buffer;
  };

  window.addEventListener("message", (event) => {
    const msg = event.data;
    if (event.source !== window || !msg || msg.tag !== TAG || msg.dir !== "page") return;
    const resolve = pending.get(msg.id);
    if (!resolve) return;
    pending.delete(msg.id);
    resolve(msg.answer || { fallback: true });
  });

  const aborted = (signal) => signal.reason ?? new DOMException("The operation was aborted.", "AbortError");

  function ask(kind, request, signal) {
    const id = `${Date.now()}.${++next}`;
    return new Promise((resolve, reject) => {
      if (signal && signal.aborted) return reject(aborted(signal));
      const onAbort = () => {
        pending.delete(id);
        window.postMessage({ tag: TAG, dir: "extension", id, kind: "abort" }, "/");
        reject(aborted(signal));
      };
      if (signal) signal.addEventListener("abort", onAbort, { once: true });
      pending.set(id, (answer) => {
        if (signal) signal.removeEventListener("abort", onAbort);
        resolve(answer);
      });
      window.postMessage({ tag: TAG, dir: "extension", id, kind, request: JSON.stringify(request) }, "/");
    });
  }

  const fail = (answer) =>
    new DOMException(answer.message || "Secrets did not make the passkey.", answer.error || "NotAllowedError");

  function credential(answer, kind, extensions) {
    const rawId = unb64(answer.credentialId);
    const clientDataJSON = unb64(answer.clientDataJSON);
    const authenticatorData = unb64(answer.authenticatorData);
    const results = extensions && extensions.credProps ? { credProps: { rk: true } } : {};
    let response;
    let json;
    if (kind === "create") {
      const publicKey = unb64(answer.publicKey);
      response = Object.create(AuthenticatorAttestationResponse.prototype, {
        clientDataJSON: { value: clientDataJSON },
        attestationObject: { value: unb64(answer.attestationObject) },
        getAuthenticatorData: { value: () => authenticatorData },
        getPublicKey: { value: () => publicKey },
        getPublicKeyAlgorithm: { value: () => answer.publicKeyAlgorithm },
        getTransports: { value: () => answer.transports.slice() },
      });
      json = {
        clientDataJSON: answer.clientDataJSON,
        attestationObject: answer.attestationObject,
        authenticatorData: answer.authenticatorData,
        publicKey: answer.publicKey,
        publicKeyAlgorithm: answer.publicKeyAlgorithm,
        transports: answer.transports.slice(),
      };
    } else {
      response = Object.create(AuthenticatorAssertionResponse.prototype, {
        clientDataJSON: { value: clientDataJSON },
        authenticatorData: { value: authenticatorData },
        signature: { value: unb64(answer.signature) },
        userHandle: { value: answer.userHandle ? unb64(answer.userHandle) : null },
      });
      json = {
        clientDataJSON: answer.clientDataJSON,
        authenticatorData: answer.authenticatorData,
        signature: answer.signature,
        userHandle: answer.userHandle || undefined,
      };
    }
    return Object.create(PublicKeyCredential.prototype, {
      id: { value: answer.credentialId },
      rawId: { value: rawId },
      type: { value: "public-key" },
      authenticatorAttachment: { value: "platform" },
      response: { value: response },
      getClientExtensionResults: { value: () => results },
      toJSON: {
        value: () => ({
          id: answer.credentialId,
          rawId: answer.credentialId,
          type: "public-key",
          authenticatorAttachment: "platform",
          clientExtensionResults: results,
          response: json,
        }),
      },
    });
  }

  credentials.create = async function create(options) {
    const pk = options && options.publicKey;
    if (!pk) return nativeCreate(options);
    const request = {
      rpId: pk.rp && pk.rp.id,
      rpName: (pk.rp && pk.rp.name) || "",
      user: { id: b64(pk.user.id), name: pk.user.name || "", displayName: pk.user.displayName || "" },
      challenge: b64(pk.challenge),
      algorithms: (pk.pubKeyCredParams || []).map((p) => p.alg),
      exclude: (pk.excludeCredentials || []).map((c) => b64(c.id)),
    };
    const answer = await ask("create", request, options.signal);
    if (answer.fallback) return nativeCreate(options);
    if (!answer.ok) throw fail(answer);
    return credential(answer, "create", pk.extensions);
  };

  credentials.get = async function get(options) {
    const pk = options && options.publicKey;
    // The autofill list belongs to the browser. Secrets answers when the site asks outright.
    if (!pk || options.mediation === "conditional") return nativeGet(options);
    const request = {
      rpId: pk.rpId,
      challenge: b64(pk.challenge),
      allow: (pk.allowCredentials || []).map((c) => b64(c.id)),
    };
    const answer = await ask("get", request, options.signal);
    if (answer.fallback) return nativeGet(options);
    if (!answer.ok) throw fail(answer);
    return credential(answer, "get", pk.extensions);
  };

  // Secrets checks the person before every passkey, so sites may offer passkeys here.
  PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable = async () => true;
})();
