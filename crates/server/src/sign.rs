//! Signing PDFs with the server's certificate, so that a reader can tell who
//! made a file and whether it was changed since.
//!
//! The signature is not seen on the page. It is a detached PKCS #7 signature
//! over the whole file, without a timestamp from an outside service.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use aws_lc_rs::digest::{self, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{self, EcdsaKeyPair, RsaKeyPair, UnparsedPublicKey};
use cms::cert::{CertificateChoices, IssuerAndSerialNumber};
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{
    CertificateSet, EncapsulatedContentInfo, SignedData, SignerIdentifier, SignerInfo, SignerInfos,
};
use der::asn1::{ObjectIdentifier, OctetString, SetOfVec, UtcTime};
use der::{Any, Encode};
use lopdf::{Document, Object, ObjectId, StringFormat, dictionary};
use serde::Deserialize;
use x509_cert::Certificate;
use x509_cert::attr::Attribute;
use x509_cert::spki::AlgorithmIdentifierOwned;

use crate::protect::Protect;
use crate::render::{Failure, Kind};

/// `[signing]`: the certificate PDFs are signed with.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signing {
    /// PEM: the certificate, then any that vouch for it.
    certificate: PathBuf,
    /// PEM: its private key, not encrypted.
    key: PathBuf,
    /// Shown by readers beside the signature.
    reason: Option<String>,
}

enum Key {
    Rsa(RsaKeyPair),
    P256(EcdsaKeyPair),
    P384(EcdsaKeyPair),
}

pub struct Signer {
    /// The one that signs is first.
    certificates: Vec<Certificate>,
    key: Key,
    reason: Option<String>,
}

const DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.1");
const SIGNED_DATA: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.7.2");
const CONTENT_TYPE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.3");
const MESSAGE_DIGEST: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.4");
const SIGNING_TIME: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.5");
const SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");
const SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.2");
const RSA_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.11");
const ECDSA_SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.2");
const ECDSA_SHA384: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.10045.4.3.3");

/// The room left in the file for the signature and its certificates.
const ROOM: usize = 16 * 1024;
/// Stands for a number of the signed range until it is known.
const UNKNOWN: i64 = 9_999_999_999;

impl Key {
    fn read(pem: &[u8]) -> Result<Self, String> {
        let advice = "give an unencrypted RSA, P-256 or P-384 key in PEM that begins \
                      \"BEGIN PRIVATE KEY\"; openssl pkcs8 -topk8 -nocrypt makes one.";
        let (label, bytes) = der::pem::decode_vec(pem).map_err(|_| advice)?;
        if label != "PRIVATE KEY" {
            return Err(advice.into());
        }
        if let Ok(key) = RsaKeyPair::from_pkcs8(&bytes) {
            return Ok(Self::Rsa(key));
        }
        let ecdsa = |kind| EcdsaKeyPair::from_pkcs8(kind, &bytes);
        if let Ok(key) = ecdsa(&signature::ECDSA_P256_SHA256_ASN1_SIGNING) {
            return Ok(Self::P256(key));
        }
        ecdsa(&signature::ECDSA_P384_SHA384_ASN1_SIGNING)
            .map(Self::P384)
            .map_err(|_| advice.into())
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, String> {
        let random = SystemRandom::new();
        let failed = |_| "The key would not sign.".to_owned();
        match self {
            Self::Rsa(key) => {
                let mut signature = vec![0; key.public_modulus_len()];
                key.sign(
                    &signature::RSA_PKCS1_SHA256,
                    &random,
                    message,
                    &mut signature,
                )
                .map_err(failed)?;
                Ok(signature)
            }
            Self::P256(key) | Self::P384(key) => key
                .sign(&random, message)
                .map(|s| s.as_ref().to_vec())
                .map_err(failed),
        }
    }

    fn matches(&self, certificate: &Certificate) -> Result<bool, String> {
        let public = certificate
            .tbs_certificate
            .subject_public_key_info
            .subject_public_key
            .raw_bytes();
        let kind: &dyn signature::VerificationAlgorithm = match self {
            Self::Rsa(_) => &signature::RSA_PKCS1_2048_8192_SHA256,
            Self::P256(_) => &signature::ECDSA_P256_SHA256_ASN1,
            Self::P384(_) => &signature::ECDSA_P384_SHA384_ASN1,
        };
        let message = b"does this key belong to this certificate";
        let signed = self.sign(message)?;
        Ok(UnparsedPublicKey::new(kind, public)
            .verify(message, &signed)
            .is_ok())
    }

    fn digest(&self) -> (&'static digest::Algorithm, ObjectIdentifier) {
        match self {
            Self::P384(_) => (&digest::SHA384, SHA384),
            _ => (&digest::SHA256, SHA256),
        }
    }

    fn algorithm(&self) -> AlgorithmIdentifierOwned {
        let (oid, parameters) = match self {
            // RSA's parameters are written as NULL; ECDSA's are left out.
            Self::Rsa(_) => (RSA_SHA256, Some(Any::null())),
            Self::P256(_) => (ECDSA_SHA256, None),
            Self::P384(_) => (ECDSA_SHA384, None),
        };
        AlgorithmIdentifierOwned { oid, parameters }
    }
}

/// A PDF string that may hold any character.
fn text(value: &str) -> Object {
    let bytes = match value.is_ascii() {
        true => value.as_bytes().to_vec(),
        false => [0xfe, 0xff]
            .into_iter()
            .chain(value.encode_utf16().flat_map(u16::to_be_bytes))
            .collect(),
    };
    Object::String(bytes, StringFormat::Literal)
}

fn empty_signature() -> Object {
    Object::String(vec![0; ROOM], StringFormat::Hexadecimal)
}

fn find(within: &[u8], wanted: &[u8]) -> Option<usize> {
    within.windows(wanted.len()).position(|w| w == wanted)
}

impl Signer {
    pub fn open(settings: &Signing) -> Result<Self, String> {
        let read = |path: &Path| {
            std::fs::read(path)
                .map_err(|e| format!("[signing]: cannot read {}: {e}", path.display()))
        };
        let (certificate, key) = (read(&settings.certificate)?, read(&settings.key)?);
        Self::from_pem(&certificate, &key, settings.reason.clone())
    }

    /// The certificate, then any that vouch for it, and its key.
    pub fn from_pem(chain: &[u8], key: &[u8], reason: Option<String>) -> Result<Self, String> {
        let certificates = Certificate::load_pem_chain(chain)
            .ok()
            .filter(|c| !c.is_empty())
            .ok_or("[signing]: certificate holds no certificate in PEM.")?;
        let key = Key::read(key).map_err(|e| format!("[signing]: {e}"))?;
        if !key.matches(&certificates[0])? {
            return Err("[signing]: the key does not belong to the first certificate.".into());
        }
        Ok(Self {
            certificates,
            key,
            reason,
        })
    }

    /// Why the certificate cannot be used today.
    pub fn unusable(&self) -> Option<&'static str> {
        let validity = &self.certificates[0].tbs_certificate.validity;
        let now = SystemTime::now();
        if now < validity.not_before.to_system_time() {
            Some("The signing certificate is not yet valid.")
        } else if now > validity.not_after.to_system_time() {
            Some("The signing certificate has expired.")
        } else {
            None
        }
    }

    /// Who it signs as, until when, and why it cannot today.
    pub fn about(&self) -> (String, String, Option<&'static str>) {
        let until = self.certificates[0].tbs_certificate.validity.not_after;
        let until = jiff::Timestamp::try_from(until.to_system_time())
            .map(|time| time.to_string())
            .unwrap_or_default();
        (self.name(), until, self.unusable())
    }

    /// The signature of `signed`, as it goes in the file.
    fn signature(&self, signed: &[u8]) -> Result<Vec<u8>, String> {
        let failed = |e: der::Error| format!("The signature cannot be made: {e}");
        let (algorithm, oid) = self.key.digest();
        let digest_alg = AlgorithmIdentifierOwned {
            oid,
            parameters: None,
        };
        let attribute = |oid, value: Any| -> Result<Attribute, der::Error> {
            Ok(Attribute {
                oid,
                values: SetOfVec::try_from(vec![value])?,
            })
        };
        let time = UtcTime::from_system_time(SystemTime::now()).map_err(failed)?;
        let hashed = OctetString::new(digest(algorithm, signed).as_ref()).map_err(failed)?;
        let attributes = SetOfVec::try_from(vec![
            attribute(CONTENT_TYPE, Any::encode_from(&DATA).map_err(failed)?).map_err(failed)?,
            attribute(SIGNING_TIME, Any::encode_from(&time).map_err(failed)?).map_err(failed)?,
            attribute(MESSAGE_DIGEST, Any::encode_from(&hashed).map_err(failed)?)
                .map_err(failed)?,
        ])
        .map_err(failed)?;
        let value = self.key.sign(&attributes.to_der().map_err(failed)?)?;
        let signer = &self.certificates[0].tbs_certificate;
        let info = SignerInfo {
            version: CmsVersion::V1,
            sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber {
                issuer: signer.issuer.clone(),
                serial_number: signer.serial_number.clone(),
            }),
            digest_alg: digest_alg.clone(),
            signed_attrs: Some(attributes),
            signature_algorithm: self.key.algorithm(),
            signature: OctetString::new(value).map_err(failed)?,
            unsigned_attrs: None,
        };
        let certificates = self
            .certificates
            .iter()
            .map(|c| CertificateChoices::Certificate(c.clone()))
            .collect::<Vec<_>>();
        let data = SignedData {
            version: CmsVersion::V1,
            digest_algorithms: SetOfVec::try_from(vec![digest_alg]).map_err(failed)?,
            encap_content_info: EncapsulatedContentInfo {
                econtent_type: DATA,
                econtent: None,
            },
            certificates: Some(CertificateSet(
                SetOfVec::try_from(certificates).map_err(failed)?,
            )),
            crls: None,
            signer_infos: SignerInfos(SetOfVec::try_from(vec![info]).map_err(failed)?),
        };
        ContentInfo {
            content_type: SIGNED_DATA,
            content: Any::encode_from(&data).map_err(failed)?,
        }
        .to_der()
        .map_err(failed)
    }

    /// The name on the certificate.
    fn name(&self) -> String {
        let subject = self.certificates[0].tbs_certificate.subject.to_string();
        let common = subject.split(',').find_map(|part| part.strip_prefix("CN="));
        common.unwrap_or(&subject).to_owned()
    }

    /// Adds an unfilled signature field to the first page.
    fn prepare(&self, document: &mut Document) -> Result<ObjectId, String> {
        let failed = |e: lopdf::Error| format!("The PDF cannot be signed: {e}");
        let page = *document
            .get_pages()
            .values()
            .next()
            .ok_or("A PDF with no pages cannot be signed.")?;
        let when = jiff::Timestamp::now()
            .strftime("D:%Y%m%d%H%M%SZ")
            .to_string();
        let mut signature = dictionary! {
            "Type" => "Sig",
            "Filter" => "Adobe.PPKLite",
            "SubFilter" => "adbe.pkcs7.detached",
            "ByteRange" => vec![0.into(), UNKNOWN.into(), UNKNOWN.into(), UNKNOWN.into()],
            "Contents" => empty_signature(),
            "M" => text(&when),
            "Name" => text(&self.name()),
        };
        if let Some(reason) = &self.reason {
            signature.set("Reason", text(reason));
        }
        let signature = document.add_object(signature);
        let field = document.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "FT" => "Sig",
            "T" => text("Signature1"),
            "V" => signature,
            // No size: nothing is seen. Printed and locked.
            "Rect" => vec![0.into(), 0.into(), 0.into(), 0.into()],
            "F" => 132,
            "P" => page,
        });
        let mut annotations = match document
            .get_dictionary(page)
            .map_err(failed)?
            .get(b"Annots")
        {
            Ok(Object::Reference(id)) => document
                .get_object(*id)
                .and_then(Object::as_array)
                .map_err(failed)?
                .clone(),
            Ok(found) => found.as_array().map_err(failed)?.clone(),
            Err(_) => Vec::new(),
        };
        annotations.push(field.into());
        document
            .get_dictionary_mut(page)
            .map_err(failed)?
            .set("Annots", annotations);
        document.catalog_mut().map_err(failed)?.set(
            "AcroForm",
            dictionary! { "Fields" => vec![field.into()], "SigFlags" => 3 },
        );
        Ok(signature)
    }

    /// Fills in the range and the signature of a written file.
    fn seal(&self, pdf: &mut [u8]) -> Result<(), String> {
        let lost = "The place for the signature is not in the PDF.";
        let mut hole = vec![b'0'; ROOM * 2 + 2];
        hole[0] = b'<';
        hole[ROOM * 2 + 1] = b'>';
        let start = find(pdf, &hole).ok_or(lost)?;
        let end = start + hole.len();
        let unknown = format!("0 {UNKNOWN} {UNKNOWN} {UNKNOWN}");
        let at = find(pdf, unknown.as_bytes()).ok_or(lost)?;
        let range = format!("0 {start} {end} {}", pdf.len() - end);
        // Spaces keep the file as long as it was.
        let range = format!("{range:<width$}", width = unknown.len());
        pdf[at..at + unknown.len()].copy_from_slice(range.as_bytes());

        let signed = [&pdf[..start], &pdf[end..]].concat();
        let signature = self.signature(&signed)?;
        if signature.len() > ROOM {
            return Err("The certificates are too large to sign with.".into());
        }
        let written: String = signature.iter().map(|b| format!("{b:02x}")).collect();
        pdf[start + 1..start + 1 + written.len()].copy_from_slice(written.as_bytes());
        Ok(())
    }
}

/// `pdf` protected, signed, or both. A signature goes over the protected file.
pub fn finish(
    pdf: &[u8],
    protect: Option<&Protect>,
    signer: Option<&Signer>,
) -> Result<Vec<u8>, String> {
    if let Some(why) = signer.and_then(Signer::unusable) {
        return Err(why.into());
    }
    let mut document =
        Document::load_mem(pdf).map_err(|e| format!("The PDF cannot be read: {e}"))?;
    let field = signer
        .map(|signer| signer.prepare(&mut document))
        .transpose()?;
    if let Some(protect) = protect {
        protect.encrypt(&mut document)?;
        // A signature is never encrypted, and readers do not decrypt it.
        if let Some(field) = field {
            document
                .get_dictionary_mut(field)
                .map_err(|e| e.to_string())?
                .set("Contents", empty_signature());
        }
    }
    let mut out = Vec::new();
    document
        .save_to(&mut out)
        .map_err(|e| format!("The PDF cannot be written: {e}"))?;
    if let Some(signer) = signer {
        signer.seal(&mut out)?;
    }
    Ok(out)
}

/// [`finish`], off the thread that takes requests.
pub async fn finished(
    pdf: Vec<u8>,
    protect: Option<Protect>,
    signer: Option<Arc<Signer>>,
) -> Result<Vec<u8>, Failure> {
    if protect.is_none() && signer.is_none() {
        return Ok(pdf);
    }
    let internal = |e: String| Failure::new(Kind::Internal, e);
    let work =
        tokio::task::spawn_blocking(move || finish(&pdf, protect.as_ref(), signer.as_deref()));
    work.await
        .map_err(|e| internal(e.to_string()))?
        .map_err(internal)
}
