(async function () {
  const s = crypto.subtle, text = (t) => new TextEncoder().encode(t);
  const hex = (b) => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, '0')).join('');
  const un = (h) => Uint8Array.from(h.match(/../g) || [], (p) => parseInt(p, 16));
  const count = (n) => Uint8Array.from({ length: n }, (_, i) => i);
  const say = (name, value) => console.log(name + '=' + value);
  const error = async (work) => { try { await work(); return 'none'; } catch (e) { return e.name; } };
  const all = ['encrypt', 'decrypt'];
  for (const bits of [16, 24, 32]) {
    const key = count(bits), data = count(37);
    const gcm = await s.importKey('raw', key, 'AES-GCM', false, all);
    const a = { name: 'AES-GCM', iv: count(12), additionalData: text('extra') }, b = { name: 'aes-gcm', iv: count(20), tagLength: 96 };
    const sealed = await s.encrypt(a, gcm, data), other = await s.encrypt(b, gcm, data);
    say('gcm' + bits, hex(sealed)); say('gcmb' + bits, hex(other));
    say('open' + bits, hex(await s.decrypt(a, gcm, sealed)) + hex(await s.decrypt(b, gcm, other)));
    const bad = new Uint8Array(sealed); bad[3] ^= 1;
    say('bad' + bits, await error(() => s.decrypt(a, gcm, bad)));
    const cbc = await s.importKey('raw', key, 'AES-CBC', false, all), iv = { name: 'AES-CBC', iv: count(16) };
    const hidden = await s.encrypt(iv, cbc, data);
    say('cbc' + bits, hex(hidden) + ' ' + hex(await s.decrypt(iv, cbc, hidden)));
    const ctr = await s.importKey('raw', key, 'AES-CTR', false, all), c = { name: 'AES-CTR', counter: un('ff'.repeat(16)), length: 8 };
    say('ctr' + bits, hex(await s.encrypt(c, ctr, data)));
    const wrap = await s.importKey('raw', key, 'AES-KW', false, ['wrapKey', 'unwrapKey']);
    const inner = await s.importKey('raw', count(32), 'AES-CBC', true, all), wrapped = await s.wrapKey('raw', inner, wrap, 'AES-KW');
    const back = await s.unwrapKey('raw', wrapped, wrap, 'AES-KW', 'AES-CBC', true, all);
    say('kw' + bits, hex(wrapped) + ' ' + hex(await s.exportKey('raw', back)));
  }
  for (const hash of ['SHA-1', 'SHA-256', 'SHA-384', 'SHA-512']) {
    say('digest ' + hash, hex(await s.digest(hash, text('abc'))));
    const mac = await s.importKey('raw', count(140), { name: 'HMAC', hash }, true, ['sign', 'verify']), sign = await s.sign('HMAC', mac, text('abc'));
    say('hmac ' + hash, hex(sign) + (await s.verify('HMAC', mac, sign, text('abc'))) + (await s.verify('HMAC', mac, sign, text('abd'))));
    say('jwk ' + hash, JSON.stringify((await s.exportKey('jwk', mac)).alg));
    const word = await s.importKey('raw', text('password'), 'PBKDF2', false, ['deriveBits', 'deriveKey']);
    say('pbkdf2 ' + hash, hex(await s.deriveBits({ name: 'PBKDF2', hash, salt: text('salt'), iterations: 3 }, word, 560)));
    const secret = await s.importKey('raw', count(22), 'HKDF', false, ['deriveBits']);
    say('hkdf ' + hash, hex(await s.deriveBits({ name: 'HKDF', hash, salt: new Uint8Array(), info: text('info') }, secret, 560)));
  }
  for (const [namedCurve, size] of [['P-256', 32], ['P-384', 48]]) {
    const dsa = { name: 'ECDSA', namedCurve }, dh = { name: 'ECDH', namedCurve }, how = { name: 'ECDSA', hash: 'SHA-256' };
    const pair = await s.generateKey(dsa, true, ['sign', 'verify']), sign = await s.sign(how, pair.privateKey, text('abc'));
    say('ecdsa ' + namedCurve, [sign.byteLength, await s.verify(how, pair.publicKey, sign, text('abc')), await s.verify(how, pair.publicKey, sign, text('abd')),
      pair.publicKey.usages, pair.privateKey.usages, pair.publicKey.extractable]);
    for (const form of ['pkcs8', 'jwk']) {
      const again = await s.importKey(form, await s.exportKey(form, pair.privateKey), dsa, true, ['sign']);
      say(form + ' ' + namedCurve, await s.verify(how, pair.publicKey, await s.sign(how, again, text('x')), text('x')));
    }
    for (const form of ['spki', 'raw', 'jwk']) {
      const again = await s.importKey(form, await s.exportKey(form, pair.publicKey), dsa, true, ['verify']);
      say(form + ' public ' + namedCurve, await s.verify(how, again, sign, text('abc')));
    }
    const one = await s.generateKey(dh, false, ['deriveBits', 'deriveKey']), two = await s.generateKey(dh, false, ['deriveBits']);
    const left = await s.deriveBits({ name: 'ECDH', public: two.publicKey }, one.privateKey, size * 8), right = await s.deriveBits({ name: 'ECDH', public: one.publicKey }, two.privateKey, size * 8);
    say('ecdh ' + namedCurve, hex(left) === hex(right) && left.byteLength === size);
    const shared = await s.deriveKey({ name: 'ECDH', public: two.publicKey }, one.privateKey, { name: 'AES-GCM', length: 256 }, true, ['encrypt']);
    say('derived ' + namedCurve, hex(await s.exportKey('raw', shared)) === hex(left.slice(0, 32)));
    say('hidden ' + namedCurve, await error(() => s.exportKey('pkcs8', one.privateKey)));
  }
  const known = {'P-256':{spki: '3059301306072a8648ce3d020106082a8648ce3d030107034200045c798ccd3bcc602427d1abab2f2d80dc32bc131d69133aa5b353513a8a2c7f34a79347dfb7ff1d46e62a8d5550beb1d092e1dbd0c2323b10f93baa99b16a8825',pkcs8: '308187020100301306072a8648ce3d020106082a8648ce3d030107046d306b02010104206089284f332e82b9b7a1f43e7c49fd61cc6628c10f7a354a92e3c874a69203f2a144034200045c798ccd3bcc602427d1abab2f2d80dc32bc131d69133aa5b353513a8a2c7f34a79347dfb7ff1d46e62a8d5550beb1d092e1dbd0c2323b10f93baa99b16a8825',signature: '3a76eb32c1407040be5e48b1a8d9f0cba6f4e37e03d82c0ee2d706dde2ba70e99cdfde026db16fcf6c3b979e9e9f9723f7adcb2927f35ea0243d73d852940f91'},'P-384':{spki: '3076301006072a8648ce3d020106052b810400220362000423f9d5b14a78ea587e43747d3b5a55a99a64464a67a417ae7f21ed2faa3439de4aa03fbabb06241f22e6c284426ddba2a2547abb59e32af74edf5e9f1534fe08fdb352698552bfdb4a7fce3cb79af109bc0bb147bb53265351d50cb039bfeeb5',pkcs8: '3081b6020100301006072a8648ce3d020106052b8104002204819e30819b0201010430ab980589ee0506d301328deed3cae4272a4210693957c72aea840eb6835baa4a111944e8895e00d59a996543ea9a13ffa1640362000423f9d5b14a78ea587e43747d3b5a55a99a64464a67a417ae7f21ed2faa3439de4aa03fbabb06241f22e6c284426ddba2a2547abb59e32af74edf5e9f1534fe08fdb352698552bfdb4a7fce3cb79af109bc0bb147bb53265351d50cb039bfeeb5',signature: '592aeecd272b01fc0c6176ae65431f59e50fb81dd5bcfe67628e007677abc3078f815ef3b688a93163330ede91b55165bf72251f8ca347de9613910a17e9a7e15fa9d0c82ccf7578f3f39ba9285e9ab2688efed5d8b12b90dafe76f34d607f4b'}};
  for (const [namedCurve, key] of Object.entries(known)) {
    const verify = await s.importKey('spki', un(key.spki), { name: 'ECDSA', namedCurve }, true, ['verify']);
    say('foreign ' + namedCurve, await s.verify({ name: 'ECDSA', hash: 'SHA-256' }, verify, un(key.signature), text('abc')));
    const secret = await s.importKey('pkcs8', un(key.pkcs8), { name: 'ECDSA', namedCurve }, true, ['sign']);
    say('pkcs8 same ' + namedCurve, hex(await s.exportKey('pkcs8', secret)) === key.pkcs8);
    say('spki same ' + namedCurve, hex(await s.exportKey('spki', verify)) === key.spki);
  }
  const aes = await s.importKey('raw', count(16), 'AES-GCM', false, ['encrypt']);
  say('errors', [
    await error(() => s.decrypt({ name: 'AES-GCM', iv: count(12) }, aes, count(20))), await error(() => s.exportKey('raw', aes)),
    await error(() => s.encrypt({ name: 'AES-CBC', iv: count(16) }, aes, count(20))), await error(() => s.importKey('raw', count(15), 'AES-GCM', false, all)),
    await error(() => s.importKey('raw', count(16), 'AES-GCM', false, [])), await error(() => s.importKey('raw', count(16), 'AES-GCM', false, ['sign'])),
    await error(() => s.digest('MD5', count(1))), await error(() => s.encrypt({ name: 'AES-GCM' }, aes, count(1)))]);
  say('names', [Object.prototype.toString.call(s), Object.prototype.toString.call(aes), aes.type, aes.usages, JSON.stringify(aes.algorithm)]);
})().then(() => console.log('end'), (e) => console.log('failed ' + e.name + ' ' + e.message));
