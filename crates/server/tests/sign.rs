//! Signed PDFs, asked of the built program over HTTP. The certificate is made
//! for the test.

use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::str::FromStr;
use std::time::{Duration, Instant, SystemTime};

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{
    ECDSA_P256_SHA256_ASN1, ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair,
    UnparsedPublicKey,
};
use cms::content_info::ContentInfo;
use cms::signed_data::SignedData;
use der::asn1::{BitString, ObjectIdentifier, OctetString};
use der::pem::LineEnding;
use der::{Any, Decode, Encode};
use lopdf::{Document, LoadOptions};
use serde_json::{Value, json};
use x509_cert::certificate::{Certificate, TbsCertificate, Version};
use x509_cert::name::Name;
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};
use x509_cert::time::{Time, Validity};

const PROGRAM: &str = env!("CARGO_BIN_EXE_typesmith-server");

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(data: &Path, words: &[&str]) -> String {
    let output = Command::new(PROGRAM)
        .args(words)
        .arg("--data-dir")
        .arg(data)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    String::from_utf8(output.stdout).unwrap()
}

/// Writes a self-signed certificate and its key, and gives the public key.
fn certificate(folder: &Path) -> Vec<u8> {
    let random = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &random).unwrap();
    let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, pkcs8.as_ref()).unwrap();
    let public = key.public_key().as_ref().to_vec();
    let oid = |text| ObjectIdentifier::new(text).unwrap();
    let algorithm = AlgorithmIdentifierOwned {
        oid: oid("1.2.840.10045.4.3.2"),
        parameters: None,
    };
    let name = Name::from_str("CN=Test Signer").unwrap();
    let now = SystemTime::now();
    let time = |at: SystemTime| Time::try_from(at).unwrap();
    let day = Duration::from_secs(86_400);
    let tbs = TbsCertificate {
        version: Version::V3,
        serial_number: SerialNumber::new(&[1]).unwrap(),
        signature: algorithm.clone(),
        issuer: name.clone(),
        validity: Validity {
            not_before: time(now - day),
            not_after: time(now + day),
        },
        subject: name,
        subject_public_key_info: SubjectPublicKeyInfoOwned {
            algorithm: AlgorithmIdentifierOwned {
                oid: oid("1.2.840.10045.2.1"),
                parameters: Some(Any::encode_from(&oid("1.2.840.10045.3.1.7")).unwrap()),
            },
            subject_public_key: BitString::from_bytes(&public).unwrap(),
        },
        issuer_unique_id: None,
        subject_unique_id: None,
        extensions: None,
    };
    let signed = key.sign(&random, &tbs.to_der().unwrap()).unwrap();
    let made = Certificate {
        tbs_certificate: tbs,
        signature_algorithm: algorithm,
        signature: BitString::from_bytes(signed.as_ref()).unwrap(),
    };
    let pem = |label, bytes: &[u8]| der::pem::encode_string(label, LineEnding::LF, bytes).unwrap();
    let written = pem("CERTIFICATE", &made.to_der().unwrap());
    std::fs::write(folder.join("signing.pem"), written).unwrap();
    std::fs::write(
        folder.join("signing.key"),
        pem("PRIVATE KEY", pkcs8.as_ref()),
    )
    .unwrap();
    public
}

/// Checks that the signature covers the whole file but itself, and that the
/// certificate's key made it.
fn check(pdf: &[u8], public: &[u8]) {
    let after = |marker: &[u8]| {
        let at = pdf.windows(marker.len()).position(|w| w == marker).unwrap();
        at + marker.len()
    };
    let at = after(b"/ByteRange");
    let text = String::from_utf8_lossy(&pdf[at..at + 80]);
    let text = &text[text.find('[').unwrap() + 1..text.find(']').unwrap()];
    let range: Vec<usize> = text
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    assert_eq!(range[0], 0);
    assert_eq!(range[2] + range[3], pdf.len());
    assert_eq!((pdf[range[1]], pdf[range[2] - 1]), (b'<', b'>'));

    let written = &pdf[range[1] + 1..range[2] - 1];
    let bytes: Vec<u8> = written
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    // The room after the signature is zeros.
    let length = 4 + usize::from(u16::from_be_bytes([bytes[2], bytes[3]]));
    let content = ContentInfo::from_der(&bytes[..length]).unwrap();
    let data: SignedData = content.content.decode_as().unwrap();
    let info = data.signer_infos.0.iter().next().unwrap();
    let attributes = info.signed_attrs.as_ref().unwrap();
    let covered = [&pdf[..range[1]], &pdf[range[2]..]].concat();
    let message_digest = ObjectIdentifier::new("1.2.840.113549.1.9.4").unwrap();
    let claimed = attributes
        .iter()
        .find(|a| a.oid == message_digest)
        .and_then(|a| a.values.iter().next())
        .map(|v| v.decode_as::<OctetString>().unwrap())
        .unwrap();
    assert_eq!(claimed.as_bytes(), digest(&SHA256, &covered).as_ref());
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, public)
        .verify(&attributes.to_der().unwrap(), info.signature.as_bytes())
        .unwrap();
}

fn serve(data: &Path, config: &Path) -> (Running, String) {
    let address = {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        free.local_addr().unwrap().to_string()
    };
    let child = Command::new(PROGRAM)
        .args(["serve", "--listen", &address, "--config"])
        .arg(config)
        .arg("--data-dir")
        .arg(data)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let running = Running(child);
    let started = Instant::now();
    while TcpStream::connect(&address).is_err() {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(50));
    }
    (running, address)
}

fn request(address: &str, key: &str, method: &str, path: &str, body: &Value) -> (u16, Vec<u8>) {
    let body = match body {
        Value::Null => String::new(),
        body => body.to_string(),
    };
    let mut stream = TcpStream::connect(address).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
         Authorization: Bearer {key}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let split = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&answer[..split]);
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, answer[split + 4..].to_vec())
}

#[test]
fn what_is_asked_to_be_signed_is() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    let template = folder.path().join("note");
    std::fs::create_dir_all(&template).unwrap();
    std::fs::write(template.join("report.typ"), "= A note\n").unwrap();
    let template = template.to_str().unwrap();
    run(&data, &["template", "publish", template, "--version", "1"]);
    let made = run(&data, &["key", "create"]);
    let key = made
        .split_whitespace()
        .find(|word| word.starts_with("ts_"))
        .unwrap()
        .to_owned();
    let public = certificate(folder.path());
    let config = folder.path().join("config.toml");
    let empty = folder.path().join("empty.toml");
    std::fs::write(&empty, "").unwrap();
    std::fs::write(
        &config,
        format!(
            "[signing]\ncertificate = '{}'\nkey = '{}'\nreason = \"Issued\"\n",
            folder.path().join("signing.pem").display(),
            folder.path().join("signing.key").display()
        ),
    )
    .unwrap();

    // Without a certificate, nothing is passed off as signed.
    let signed = json!({ "template": "note", "sign": true });
    {
        let (_running, address) = serve(&data, &empty);
        let session = request(&address, &key, "GET", "/api/v1/session", &Value::Null).1;
        let session: Value = serde_json::from_slice(&session).unwrap();
        let none = json!({ "email": false, "webhooks": false, "signing": false });
        assert_eq!(session["features"], none);
        for path in ["/api/v1/render", "/api/v1/jobs"] {
            assert_eq!(request(&address, &key, "POST", path, &signed).0, 400);
        }
    }

    let (_running, address) = serve(&data, &config);
    let ask = |method: &str, path: &str, body: &Value| request(&address, &key, method, path, body);
    let ended = |path: &str| {
        let started = Instant::now();
        loop {
            let found: Value = serde_json::from_slice(&ask("GET", path, &Value::Null).1).unwrap();
            if !["queued", "running"].contains(&found["status"].as_str().unwrap()) {
                assert_eq!(found["status"], "done", "{found}");
                return;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "{found}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let accepted = |path: &str, body: Value| {
        let (status, answer) = ask("POST", path, &body);
        let answer: Value = serde_json::from_slice(&answer).unwrap();
        assert_eq!(status, 202, "{answer}");
        format!("{path}/{}", answer["id"].as_str().unwrap())
    };

    let session = ask("GET", "/api/v1/session", &Value::Null).1;
    let session: Value = serde_json::from_slice(&session).unwrap();
    assert_eq!(session["features"]["signing"], true);

    // What the Run page asks for.
    let inputs = ask("GET", "/api/v1/templates/note/inputs", &Value::Null).1;
    let inputs: Value = serde_json::from_slice(&inputs).unwrap();
    assert_eq!(inputs["query"], false);
    assert_eq!(inputs["example"], Value::Null);

    let (status, pdf) = ask("POST", "/api/v1/render", &signed);
    assert_eq!(status, 200);
    check(&pdf, &public);
    assert_eq!(Document::load_mem(&pdf).unwrap().get_pages().len(), 1);

    // Signed over the protected file.
    let both = json!({ "template": "note", "sign": true, "protect": { "password": "open" } });
    let (status, pdf) = ask("POST", "/api/v1/render", &both);
    assert_eq!(status, 200);
    check(&pdf, &public);
    let opened = Document::load_mem_with_options(&pdf, LoadOptions::with_password("open"));
    assert_eq!(opened.unwrap().get_pages().len(), 1);

    let path = accepted("/api/v1/jobs", signed.clone());
    ended(&path);
    check(&ask("GET", &format!("{path}/pdf"), &Value::Null).1, &public);

    let records = json!([{ "name": "a" }, { "name": "b" }]);
    let body = json!({ "template": "note", "sign": true, "records": records });
    let path = accepted("/api/v1/batches", body);
    ended(&path);
    let zipped = ask("GET", &format!("{path}/output"), &Value::Null).1;
    let mut zip = zip::ZipArchive::new(Cursor::new(zipped)).unwrap();
    for name in ["a.pdf", "b.pdf"] {
        let mut pdf = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut pdf).unwrap();
        check(&pdf, &public);
    }

    // A merged PDF is signed once, whole.
    let body = json!({ "template": "note", "sign": true, "output": "merged", "records": records });
    let path = accepted("/api/v1/batches", body);
    ended(&path);
    let merged = ask("GET", &format!("{path}/output"), &Value::Null).1;
    check(&merged, &public);
    assert_eq!(Document::load_mem(&merged).unwrap().get_pages().len(), 2);

    // The same certificate given in the admin page, with no [signing] filed.
    let made = run(&data, &["key", "create", "--admin", "--read"]);
    let admin = made
        .split_whitespace()
        .find(|word| word.starts_with("ts_"))
        .unwrap()
        .to_owned();
    let read = |name: &str| std::fs::read_to_string(folder.path().join(name)).unwrap();
    let given = json!({ "certificate": read("signing.pem"), "key": read("signing.key") });
    let at = "/api/v1/admin/delivery/signing";
    {
        let (_running, address) = serve(&data, &empty);
        let (status, kept) = request(&address, &admin, "PUT", at, &given);
        let kept = String::from_utf8(kept).unwrap();
        assert_eq!(status, 200, "{kept}");
        assert!(!kept.contains("PRIVATE KEY"), "{kept}");
    }
    let file = std::fs::read_to_string(data.join("delivery.json")).unwrap();
    assert!(!file.contains("PRIVATE KEY"), "{file}");
    let (_running, address) = serve(&data, &empty);
    let (status, pdf) = request(&address, &admin, "POST", "/api/v1/render", &signed);
    assert_eq!(status, 200);
    check(&pdf, &public);
}
