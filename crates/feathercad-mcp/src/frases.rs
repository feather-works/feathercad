//! As mensagens do motor (`chave` + variáveis) como a frase em português que o aplicativo mostra. A fonte é o
//! `idiomas/pt-BR.json` do aplicativo, com a mesma regra do `idioma.rs` dele: só troca `{variável}` pelo valor.

use std::sync::OnceLock;

use feathercad_core::camadas::ErroCamada;
use feathercad_core::sessao::Mensagem;
use serde_json::Value;

const PT_BR: &str = include_str!("../../feathercad/idiomas/pt-BR.json");

/// A frase pronta; sem frase no JSON, a chave e as variáveis (nunca vazia).
pub fn frase(m: &Mensagem) -> String {
    static TEXTOS: OnceLock<Value> = OnceLock::new();
    let textos = TEXTOS.get_or_init(|| serde_json::from_str(PT_BR).unwrap_or_default());
    match m.chave.split('.').fold(textos, |no, parte| &no[parte]).as_str() {
        Some(s) => m.vars.iter().fold(s.to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v)),
        None => format!("{} {:?}", m.chave, m.vars),
    }
}

pub fn erro_de_camada(e: ErroCamada) -> String {
    frase(&Mensagem::nova(e.chave()))
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::Path;

    #[test]
    fn preenche_as_variaveis_e_nunca_volta_vazia() {
        let m = Mensagem::nova("aviso.entidadesIgnoradas").com("n", "1").com("tipos", "1 LEADER");
        assert_eq!(frase(&m), "1 objeto(s) ficam de fora do desenho (ainda não suportados): 1 LEADER.");
        assert_eq!(frase(&Mensagem::nova("aviso.naoExiste").com("n", "2")), r#"aviso.naoExiste {"n": "2"}"#);
        assert_eq!(erro_de_camada(ErroCamada::NomeVazio), "O nome da camada não pode ficar vazio.");
    }

    fn chaves_do_codigo(pasta: &Path, achadas: &mut Vec<String>) {
        for item in std::fs::read_dir(pasta).unwrap() {
            let p = item.unwrap().path();
            if p.is_dir() {
                chaves_do_codigo(&p, achadas);
            } else if p.extension().is_some_and(|e| e == "rs") {
                let codigo = std::fs::read_to_string(&p).unwrap();
                achadas.extend(codigo.split('"').filter(|s| s.starts_with("aviso.") || s.starts_with("camadas.erro.")).map(str::to_string));
            }
        }
    }

    #[test]
    fn toda_chave_de_aviso_do_motor_tem_frase() {
        let mut chaves = Vec::new();
        for motor in ["../feathercad-core/src", "../feathercad-io/src"] {
            chaves_do_codigo(&Path::new(env!("CARGO_MANIFEST_DIR")).join(motor), &mut chaves);
        }
        assert!(chaves.len() > 30, "a busca não achou os avisos: {chaves:?}");
        let sem_frase: Vec<_> = chaves.iter().filter(|c| frase(&Mensagem::nova(c)).starts_with(c.as_str())).collect();
        assert!(sem_frase.is_empty(), "faltam em idiomas/pt-BR.json: {sem_frase:?}");
    }
}
