//! Os textos da interface na língua escolhida, de `idiomas/<código>.json`,
//! com o pt-BR (a referência) preenchendo o que a língua não traduziu. Nenhum texto de interface no código.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::Value;

const REFERENCIA: &str = "pt-BR";
const TEXTOS: [(&str, &str); 2] = [("pt-BR", include_str!("../idiomas/pt-BR.json")), ("en-US", include_str!("../idiomas/en-US.json"))];
const COMANDOS: [(&str, &str); 2] = [("pt-BR", include_str!("../idiomas/comandos.pt-BR.json")), ("en-US", include_str!("../idiomas/comandos.en-US.json"))];

static ATUAL: OnceLock<(String, Value)> = OnceLock::new();
static ESCOLHIDA: OnceLock<String> = OnceLock::new();

/// As línguas que existem: `(código, nome)` para a caixa das Configurações.
pub fn linguas() -> Vec<(&'static str, String)> {
    TEXTOS.iter().map(|(c, t)| (*c, serde_json::from_str::<Value>(t).ok().and_then(|v| v["idioma"]["nome"].as_str().map(str::to_string)).unwrap_or_else(|| c.to_string()))).collect()
}

/// A língua escolhida nas Configurações (vale na largada; trocar pede reabrir).
pub fn escolher(codigo: Option<&str>) {
    if let Some(c) = codigo.filter(|c| TEXTOS.iter().any(|(k, _)| k == c)) {
        let _ = ESCOLHIDA.set(c.to_string());
    }
}

/// Os textos que vêm da `feather-ui` (a chave é o próprio texto em português): `featherUi` no arquivo da língua.
pub fn ligar_feather_ui() {
    feather_ui::idioma::definir_tradutor(|pt| atual().1["featherUi"][pt].as_str());
}

pub fn codigo() -> &'static str {
    &atual().0
}

fn mesclar(base: &mut Value, por: Value) {
    match (base, por) {
        (Value::Object(b), Value::Object(p)) => {
            for (k, v) in p {
                mesclar(b.entry(k).or_insert(Value::Null), v);
            }
        }
        (b, p) => *b = p,
    }
}

fn arquivo(lista: &[(&str, &'static str)], codigo: &str) -> Value {
    let achar = |c: &str| lista.iter().find(|(k, _)| *k == c).and_then(|(_, t)| serde_json::from_str(t).ok());
    achar(codigo).or_else(|| achar(REFERENCIA)).unwrap_or(Value::Null)
}

/// A língua do sistema (`LANG=en_US.UTF-8` → `en-US`), se houver arquivo para ela; senão a referência.
fn codigo_do_sistema() -> String {
    let lang = std::env::var("FEATHERCAD_IDIOMA").or_else(|_| std::env::var("LANG")).unwrap_or_default();
    let codigo = lang.split('.').next().unwrap_or("").replace('_', "-");
    if TEXTOS.iter().any(|(k, _)| *k == codigo) {
        return codigo;
    }
    let lingua = codigo.split('-').next().unwrap_or("");
    TEXTOS.iter().map(|(k, _)| *k).find(|k| k.starts_with(lingua) && !lingua.is_empty()).unwrap_or(REFERENCIA).to_string()
}

fn atual() -> &'static (String, Value) {
    ATUAL.get_or_init(|| {
        let codigo = ESCOLHIDA.get().cloned().unwrap_or_else(codigo_do_sistema);
        let mut t = arquivo(&TEXTOS, REFERENCIA);
        if codigo != REFERENCIA {
            mesclar(&mut t, arquivo(&TEXTOS, &codigo));
        }
        (codigo, t)
    })
}

/// O texto de uma chave com ponto (`rodape.orto`), com `{variáveis}` trocadas; a própria chave se não existir.
pub fn texto_com(chave: &str, vars: &BTreeMap<String, String>) -> String {
    let mut no = &atual().1;
    for parte in chave.split('.') {
        no = &no[parte];
    }
    let Some(s) = no.as_str() else { return chave.to_string() };
    let mut saida = s.to_string();
    for (k, v) in vars {
        saida = saida.replace(&format!("{{{k}}}"), v);
    }
    saida
}

pub fn t(chave: &str) -> String {
    texto_com(chave, &BTreeMap::new())
}

/// `t` com variáveis em linha: `tv("erro.abrir", &[("motivo", &e)])`.
pub fn tv(chave: &str, vars: &[(&str, &str)]) -> String {
    texto_com(chave, &vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
}

/// A tabela de apelidos da língua (sem os do usuário): `comando → [apelidos]`.
pub fn apelidos_padrao() -> BTreeMap<String, Vec<String>> {
    serde_json::from_value(arquivo(&COMANDOS, &atual().0)["comandos"].clone()).unwrap_or_default()
}

/// O que o motor precisa da língua: separador decimal, de coordenadas, casas e a tabela de comandos (`idioma_definir`),
/// com os apelidos do usuário somados aos da língua.
pub fn para_o_motor(extras: &BTreeMap<String, Vec<String>>) -> Value {
    let i = &atual().1["idioma"];
    let regional = serde_json::json!({ "decimal": i["decimal"], "separador_de_coordenadas": i["separadorDeCoordenadas"], "casas": i["casas"] });
    let tabela = arquivo(&COMANDOS, &atual().0);
    let mut comandos = apelidos_padrao();
    // O apelido que o usuário deu a um comando sai dos outros: a escolha dele vale mais que a tabela.
    let do_usuario = |id: &str, a: &str| extras.get(id).into_iter().flatten().any(|x| x.trim().eq_ignore_ascii_case(a));
    let tomados: Vec<&String> = extras.iter().filter(|(id, _)| comandos.contains_key(*id)).flat_map(|(_, v)| v).collect();
    for (id, nomes) in comandos.iter_mut() {
        nomes.retain(|a| do_usuario(id, a) || !tomados.iter().any(|x| x.trim().eq_ignore_ascii_case(a)));
    }
    for (id, nomes) in comandos.iter_mut() {
        for a in extras.get(id).into_iter().flatten() {
            let a = a.trim().to_uppercase();
            if !a.is_empty() && !nomes.contains(&a) {
                nomes.push(a);
            }
        }
    }
    serde_json::json!({ "regional": regional, "comandos": comandos, "opcoes": tabela["opcoes"] })
}

#[cfg(test)]
mod testes {
    #[test]
    fn chaves_variaveis_e_falta() {
        assert!(super::tv("erro.abrir", &[("motivo", "X")]).contains('X'));
        assert_eq!(super::t("nao.existe"), "nao.existe");
        let m = super::para_o_motor(&Default::default());
        assert!(m["comandos"]["linha"].is_array(), "a tabela de comandos vai ao motor");
    }

    /// Todo apelido do inglês (os do AutoCAD) vale também em português, e toda dica que anuncia um apelido diz um que existe.
    #[test]
    fn apelidos_do_autocad_valem_em_portugues_e_as_dicas_nao_mentem() {
        type Tabela = std::collections::BTreeMap<String, Vec<String>>;
        let tabela = |c: &str| -> Tabela { serde_json::from_value(super::arquivo(&super::COMANDOS, c)["comandos"].clone()).unwrap() };
        let (pt, en) = (tabela("pt-BR"), tabela("en-US"));
        // Estes ainda não desenham um sólido de verdade: não ganham apelido novo.
        let de_mentira = ["cilindro3d", "esfera3d", "toro3d", "cunha3d"];
        for (id, apelidos) in en.iter().filter(|(id, _)| !de_mentira.contains(&id.as_str())) {
            for a in apelidos {
                let donos: Vec<_> = pt.iter().filter(|(_, v)| v.contains(a)).map(|(k, _)| k).collect();
                assert_eq!(donos, [id], "{a} em português");
            }
        }
        for (codigo, nomes) in [("pt-BR", &pt), ("en-US", &en)] {
            let textos = super::arquivo(&super::TEXTOS, codigo);
            for (botao, v) in textos["ribbon"]["botoes"].as_object().unwrap() {
                let dica = v["dica"].as_str().unwrap_or("");
                let Some(a) = dica.strip_suffix(')').and_then(|d| d.rsplit_once('(')).map(|(_, a)| a) else { continue };
                let parece_apelido = a.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) && a != "F12";
                assert!(!parece_apelido || nomes.values().flatten().any(|n| n == a), "{codigo}: {botao} anuncia ({a})");
            }
        }
    }

    #[test]
    fn apelido_do_usuario_vence_o_da_tabela() {
        let extras = std::collections::BTreeMap::from([("retangulo".to_string(), vec!["l".to_string()])]);
        let c = super::para_o_motor(&extras)["comandos"].clone();
        assert!(c["retangulo"].as_array().unwrap().contains(&"L".into()));
        assert!(!c["linha"].as_array().unwrap().contains(&"L".into()), "L agora é só do retângulo");
    }

    #[test]
    fn a_opiniao_esta_traduzida() {
        for (codigo, texto) in super::TEXTOS.iter().filter(|(c, _)| *c != super::REFERENCIA) {
            let v: serde_json::Value = serde_json::from_str(texto).unwrap();
            for t in feather_ui::opiniao::TEXTOS {
                let traduzido = v["featherUi"][*t].as_str().unwrap_or_else(|| panic!("{codigo}: falta \"{t}\""));
                assert_eq!(t.contains("{}"), traduzido.contains("{}"), "{codigo}: {t}");
            }
        }
    }

    #[test]
    fn o_motor_aceita_a_lingua() {
        let mut p = feathercad_ponte::Ponte::default();
        let mut extras = std::collections::BTreeMap::new();
        extras.insert("mover".to_string(), vec!["g".to_string()]);
        p.chamar("idioma_definir", super::para_o_motor(&extras).to_string().as_bytes()).unwrap();
        p.chamar("digitar", br#"{"texto":"G"}"#).unwrap();
        let e: serde_json::Value = serde_json::from_slice(&p.chamar("estado", b"").unwrap()).unwrap();
        assert_eq!(e["ferramenta"], "mover", "o apelido do usuário vale");
    }
}
