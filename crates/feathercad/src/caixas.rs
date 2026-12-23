//! As caixas de diálogo (os antigos `caixa-*.ts`): unidade, alterações não salvas, padrão de hachura, folha (inserir,
//! escala, carimbo) e exportar PDF. Cada uma só junta a escolha num pedido; quem valida e faz é o motor.

use std::path::PathBuf;

use feather_ui::dialogo::{self, Dialogo};
use feather_ui::tema::*;
use feathercad_io::Formato;
use pelicano::{button, checkbox, column, pick_list, row, svg, text, text_input, Align, Element, Font, Length, Svg};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::doc::Doc;
use crate::idioma::{t, texto_com, tv};
use crate::motor::Mensagem;

pub const UNIDADES: [&str; 5] = ["mm", "cm", "m", "in", "ft"];
const PAPEIS_PDF: [&str; 10] = ["A4", "A3", "A2", "A1", "A0", "2A0", "4A0", "8A0", "16A0", "AUTO"];
const ORIENTACOES: [&str; 3] = ["automatica", "horizontal", "vertical"];
/// Os campos do carimbo: (nome no motor, chave do rótulo).
const CAMPOS: [(&str, &str); 10] = [
    ("cliente", "cliente"),
    ("fase", "fase"),
    ("disciplina", "disciplina"),
    ("responsavel", "responsavel"),
    ("titulo", "tituloDesenho"),
    ("subtitulo", "subtitulo"),
    ("numero", "numero"),
    ("revisao", "revisao"),
    ("revisao_descricao", "revisaoDescricao"),
    ("folha", "numeroDaFolha"),
];

#[derive(Debug, Clone, Default, Deserialize)]
pub struct InfoFolha {
    pub indice: usize,
    pub papel: String,
    pub escala: f64,
    pub escala_texto: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Folhas {
    pub folhas: Vec<InfoFolha>,
    pub papeis: Vec<String>,
    pub escalas: Vec<(f64, String)>,
}

impl Folhas {
    fn rotulo(&self, f: &InfoFolha) -> String {
        tv("folha.item", &[("n", &(f.indice + 1).to_string()), ("papel", &f.papel), ("escala", &f.escala_texto)])
    }
}

/// O que fazer depois do "Salvar alterações?", com o `Doc::id` da aba perguntada (não o índice: a pessoa pode
/// trocar ou fechar abas enquanto a caixa de salvar está aberta).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Depois {
    FecharAba(u64),
    Sair(u64),
}

pub enum Caixa {
    /// Desenho novo (`None`) ou trocar a unidade do aberto (`Some(atual)`).
    Unidade { trocar: bool },
    Confirmar { nome: String, depois: Depois },
    /// Gravar em DXF perde `lista`. Sem `destino`, é o Ctrl+S sobre o DXF original: gravar assim mesmo pede outro nome.
    Perdas { id: u64, nome: String, lista: Vec<Mensagem>, destino: Option<PathBuf>, formato: Formato },
    Hachura { padroes: Vec<String>, nomes: Vec<String>, padrao: String, escalas: Vec<(f64, String)>, rotulos: Vec<String>, escala: f64, previa: Option<Svg> },
    FolhaNova { folhas: Folhas, papel: String, escala: Option<f64>, rotulos: Vec<String>, campos: Value, cobrir: bool, com_selecao: bool },
    FolhaEscala { folhas: Folhas, rotulos: Vec<String>, indice: usize, escala: Option<f64>, rotulos_escala: Vec<String> },
    /// `viewport` = a em que se entrou, ou a primeira: a escala e a trava são dela.
    Layout { de: String, nome: String, papel: String, papeis: Vec<String>, em_pe: bool, orientacoes: [String; 2], viewport: Option<u64>, escala: Option<f64>, escalas: Vec<(f64, String)>, rotulos: Vec<String>, bloqueada: bool, unico: bool },
    Carimbo { folhas: Folhas, rotulos: Vec<String>, indice: usize, campos: Value },
    /// `perdas`: o que o PDF não mostra (imagens, textos com letra que a fonte do PDF não tem).
    /// `do_papel`: exporta os `layouts` marcados, cada um no papel dele, em vez das folhas do Modelo.
    Exportar { fontes: [String; 2], do_papel: bool, layouts: Vec<(String, bool)>, perdas: (usize, usize), paginas: usize, papel: usize, papeis: Vec<String>, orientacao: String, orientacoes: Vec<String>, cores: bool, escolhidas: Vec<bool> },
}

#[derive(Debug, Clone)]
pub enum MsgCaixa {
    Fechar,
    Unidade(&'static str),
    Salvar,
    Descartar,
    Padrao(String),
    Escala(String),
    Papel(String),
    Orientacao(String),
    Folha(String),
    Campo(&'static str, String),
    Divisoria(bool),
    Cobrir(bool),
    Cores(bool),
    Fonte(String),
    Pagina(usize, bool),
    Todas(bool),
    Aplicar,
    Ajustar,
}

/// O que a caixa pede ao app quando termina.
pub enum Saida {
    Nada,
    Fechar,
    NovoDesenho(&'static str),
    Confirmado(Depois, bool),
    /// A resposta às perdas do DXF: salvar em `.fcdz` (`true`) ou gravar o DXF assim mesmo.
    Perdas(bool),
    ExportarPdf(Vec<u8>),
    Erro(String),
}

fn rotulos_escala(f: &Folhas) -> Vec<String> {
    std::iter::once(t("folha.inserir.automatica")).chain(f.escalas.iter().map(|(_, s)| s.clone())).collect()
}

impl Caixa {
    pub fn hachura(doc: &mut Doc) -> Result<Caixa, String> {
        #[derive(Deserialize)]
        struct O {
            padroes: Vec<String>,
            atual: String,
            escala: f64,
            escalas: Vec<(f64, String)>,
        }
        let o: O = doc.motor.json("hachura_opcoes", Value::Null)?;
        let nomes = o.padroes.iter().map(|p| t(&format!("hachura.padroes.{p}"))).map(|n| n.trim_start_matches("hachura.padroes.").to_string()).collect();
        let rotulos = o.escalas.iter().map(|(_, s)| s.clone()).collect();
        let mut c = Caixa::Hachura { padroes: o.padroes, nomes, padrao: o.atual, escalas: o.escalas, rotulos, escala: o.escala, previa: None };
        c.previa(doc);
        Ok(c)
    }

    fn previa(&mut self, doc: &mut Doc) {
        if let Caixa::Hachura { padrao, escala, previa, .. } = self {
            *previa = doc.motor.json::<String>("hachura_previa", json!({ "padrao": padrao, "escala": escala })).ok().and_then(|s| Svg::from_bytes(s.as_bytes()));
        }
    }

    pub fn folhas(doc: &mut Doc) -> Result<Folhas, String> {
        doc.motor.json("folha_listar", Value::Null)
    }

    pub fn folha_nova(doc: &mut Doc) -> Result<Caixa, String> {
        let folhas = Self::folhas(doc)?;
        let papel = folhas.papeis.iter().find(|p| p.as_str() == "A1").or(folhas.papeis.first()).cloned().unwrap_or_default();
        let com_selecao = doc.estado.selecionados > 0;
        Ok(Caixa::FolhaNova { rotulos: rotulos_escala(&folhas), folhas, papel, escala: None, campos: json!({}), cobrir: com_selecao, com_selecao })
    }

    pub fn folha_escala(doc: &mut Doc) -> Result<Caixa, String> {
        let folhas = Self::folhas(doc)?;
        let rotulos = folhas.folhas.iter().map(|f| folhas.rotulo(f)).collect();
        let rotulos_escala = folhas.escalas.iter().map(|(_, s)| s.clone()).collect();
        let escala = folhas.folhas.first().map(|f| f.escala);
        Ok(Caixa::FolhaEscala { folhas, rotulos, indice: 0, escala, rotulos_escala })
    }

    /// A janela de configurar o layout que está na tela.
    pub fn layout(doc: &mut Doc) -> Option<Caixa> {
        let folhas = Self::folhas(doc).ok()?;
        let l = doc.estado.layouts.iter().find(|l| Some(&l.nome) == doc.estado.aba.as_ref())?;
        let v = l.viewports.iter().find(|v| Some(v.id) == doc.estado.viewport_aberta.or(doc.moldura_escolhida())).or(l.viewports.first());
        let (mut papeis, mut escalas) = (folhas.papeis.clone(), folhas.escalas.clone());
        if !papeis.contains(&l.papel) {
            papeis.insert(0, l.papel.clone());
        }
        // Quem deu zoom ficou numa escala fora da lista: ela aparece, para aplicar sem mudar.
        let escala = v.map(|v| v.escala_modelo).filter(|e| *e > 0.0);
        if let Some(e) = escala.filter(|e| !escalas.iter().any(|(v, _)| (v - e).abs() < 1e-9)) {
            escalas.insert(0, (e, feathercad_core::folha::texto_da_escala(e)));
        }
        let rotulos = std::iter::once(t("papel.automatica")).chain(escalas.iter().map(|(_, s)| s.clone())).collect();
        Some(Caixa::Layout {
            de: l.nome.clone(),
            nome: l.nome.clone(),
            papel: l.papel.clone(),
            papeis,
            em_pe: l.altura_mm > l.largura_mm,
            orientacoes: [t("papel.deitada"), t("papel.emPe")],
            viewport: v.map(|v| v.id),
            escala,
            escalas,
            rotulos,
            bloqueada: v.is_some_and(|v| v.bloqueada),
            unico: doc.estado.layouts.len() == 1,
        })
    }

    pub fn carimbo(doc: &mut Doc) -> Result<Caixa, String> {
        let folhas = Self::folhas(doc)?;
        let rotulos = folhas.folhas.iter().map(|f| folhas.rotulo(f)).collect();
        let campos = if folhas.folhas.is_empty() { json!({}) } else { doc.motor.json("folha_campos", json!({ "indice": 0 }))? };
        Ok(Caixa::Carimbo { folhas, rotulos, indice: 0, campos })
    }

    pub fn exportar(doc: &mut Doc) -> Result<Caixa, String> {
        let paginas = doc.motor.json::<usize>("documento_folhas", Value::Null)?;
        // Com folha inserida, o papel é o dela: noutro papel o PDF encolhe e a escala do carimbo deixa de valer.
        let padrao = if Self::folhas(doc)?.folhas.is_empty() { "A3" } else { "AUTO" };
        let aba = doc.estado.aba.as_deref();
        Ok(Caixa::Exportar {
            fontes: [t("exportar.doModelo"), t("exportar.dosLayouts")],
            do_papel: aba.is_some(),
            layouts: doc.estado.layouts.iter().map(|l| (l.nome.clone(), aba.is_none_or(|a| a == l.nome))).collect(),
            perdas: doc.motor.json("pdf_perdas", Value::Null)?,
            paginas,
            papel: PAPEIS_PDF.iter().position(|p| *p == padrao).unwrap_or(0),
            papeis: PAPEIS_PDF.iter().map(|p| if *p == "AUTO" { t("exportar.papelDaFolha") } else { p.to_string() }).collect(),
            orientacao: "automatica".into(),
            orientacoes: ORIENTACOES.iter().map(|o| t(&format!("exportar.orientacoes.{o}"))).collect(),
            cores: false,
            escolhidas: vec![true; paginas],
        })
    }

    pub fn update(&mut self, msg: MsgCaixa, doc: Option<&mut Doc>) -> Saida {
        if let MsgCaixa::Fechar = msg {
            return Saida::Fechar;
        }
        match (self, msg) {
            (Caixa::Unidade { trocar: false }, MsgCaixa::Unidade(u)) => Saida::NovoDesenho(u),
            (Caixa::Unidade { trocar: true }, MsgCaixa::Unidade(u)) => {
                if let Some(d) = doc {
                    d.pedir("documento_unidade_definir", json!({ "unidade": u }));
                }
                Saida::Fechar
            }
            (Caixa::Confirmar { depois, .. }, MsgCaixa::Salvar) => Saida::Confirmado(*depois, true),
            (Caixa::Confirmar { depois, .. }, MsgCaixa::Descartar) => Saida::Confirmado(*depois, false),
            (Caixa::Perdas { .. }, MsgCaixa::Salvar) => Saida::Perdas(true),
            (Caixa::Perdas { .. }, MsgCaixa::Descartar) => Saida::Perdas(false),
            (c @ Caixa::Hachura { .. }, m) => c.update_hachura(m, doc),
            (c @ (Caixa::FolhaNova { .. } | Caixa::FolhaEscala { .. } | Caixa::Carimbo { .. }), m) => match doc {
                Some(d) => c.update_folha(m, d),
                None => Saida::Fechar,
            },
            (c @ Caixa::Layout { .. }, m) => match doc {
                Some(d) => c.update_layout(m, d),
                None => Saida::Fechar,
            },
            (c @ Caixa::Exportar { .. }, m) => match doc {
                Some(d) => c.update_exportar(m, d),
                None => Saida::Fechar,
            },
            _ => Saida::Nada,
        }
    }

    fn update_hachura(&mut self, msg: MsgCaixa, doc: Option<&mut Doc>) -> Saida {
        let Some(d) = doc else { return Saida::Fechar };
        let Caixa::Hachura { padroes, nomes, padrao, escalas, escala, .. } = self else { return Saida::Nada };
        match msg {
            MsgCaixa::Padrao(n) => {
                if let Some(i) = nomes.iter().position(|x| *x == n) {
                    *padrao = padroes[i].clone();
                }
            }
            MsgCaixa::Escala(s) => {
                if let Some((v, _)) = escalas.iter().find(|(_, r)| *r == s) {
                    *escala = *v;
                }
            }
            MsgCaixa::Aplicar => {
                return match d.motor.json::<Value>("hachura_definir", json!({ "padrao": padrao, "escala": escala })) {
                    Ok(_) => Saida::Fechar,
                    Err(e) => Saida::Erro(e),
                };
            }
            _ => return Saida::Nada,
        }
        self.previa(d);
        Saida::Nada
    }

    fn update_folha(&mut self, msg: MsgCaixa, d: &mut Doc) -> Saida {
        #[derive(Deserialize)]
        struct R {
            estado: crate::motor::Estado,
        }
        let mut aplicar = |pedido: &str, corpo: Value| match d.motor.json::<R>(pedido, corpo) {
            Ok(r) => {
                d.aplicar(r.estado);
                Saida::Fechar
            }
            Err(e) => Saida::Erro(e),
        };
        match (self, msg) {
            (Caixa::FolhaNova { papel, .. }, MsgCaixa::Papel(p)) => *papel = p,
            (Caixa::FolhaNova { folhas, escala, .. }, MsgCaixa::Escala(s)) => *escala = folhas.escalas.iter().find(|(_, r)| *r == s).map(|(v, _)| *v),
            (Caixa::FolhaNova { campos, .. } | Caixa::Carimbo { campos, .. }, MsgCaixa::Campo(c, v)) => campos[c] = Value::String(v),
            (Caixa::FolhaNova { campos, .. } | Caixa::Carimbo { campos, .. }, MsgCaixa::Divisoria(v)) => campos["divisoria"] = Value::Bool(v),
            (Caixa::FolhaNova { cobrir, .. }, MsgCaixa::Cobrir(v)) => *cobrir = v,
            (Caixa::FolhaNova { papel, escala, campos, cobrir, .. }, MsgCaixa::Aplicar) => {
                let mut p = json!({ "papel": papel, "campos": campos, "cobrir_selecao": *cobrir });
                if let Some(e) = escala {
                    p["escala"] = json!(e);
                }
                let s = aplicar("folha_inserir", p);
                d.ajustar();
                return s;
            }
            (Caixa::FolhaEscala { folhas, rotulos, indice, escala, .. }, MsgCaixa::Folha(f)) => {
                *indice = rotulos.iter().position(|r| *r == f).unwrap_or(0);
                *escala = folhas.folhas.get(*indice).map(|f| f.escala);
            }
            (Caixa::FolhaEscala { folhas, escala, .. }, MsgCaixa::Escala(s)) => *escala = folhas.escalas.iter().find(|(_, r)| *r == s).map(|(v, _)| *v),
            (Caixa::FolhaEscala { indice, escala: Some(e), .. }, MsgCaixa::Aplicar) => {
                let s = aplicar("folha_escala", json!({ "indice": indice, "escala": e }));
                d.ajustar();
                return s;
            }
            (Caixa::FolhaEscala { indice, .. }, MsgCaixa::Ajustar) => {
                let s = aplicar("folha_ajustar", json!({ "indice": indice }));
                d.ajustar();
                return s;
            }
            (Caixa::Carimbo { rotulos, indice, campos, .. }, MsgCaixa::Folha(f)) => {
                *indice = rotulos.iter().position(|r| *r == f).unwrap_or(0);
                *campos = d.motor.json("folha_campos", json!({ "indice": *indice })).unwrap_or_else(|_| json!({}));
            }
            (Caixa::Carimbo { indice, campos, .. }, MsgCaixa::Aplicar) => return aplicar("folha_campos_definir", json!({ "indice": indice, "campos": campos })),
            _ => {}
        }
        Saida::Nada
    }

    fn update_layout(&mut self, msg: MsgCaixa, d: &mut Doc) -> Saida {
        let Caixa::Layout { de, nome, papel, em_pe, viewport, escala, escalas, bloqueada, .. } = self else { return Saida::Nada };
        let pedido = match msg {
            MsgCaixa::Campo(_, v) => {
                *nome = v;
                return Saida::Nada;
            }
            MsgCaixa::Papel(p) => {
                *papel = p;
                return Saida::Nada;
            }
            MsgCaixa::Orientacao(o) => {
                *em_pe = o == t("papel.emPe");
                return Saida::Nada;
            }
            MsgCaixa::Escala(s) => {
                *escala = escalas.iter().find(|(_, r)| *r == s).map(|(v, _)| *v);
                return Saida::Nada;
            }
            MsgCaixa::Cobrir(v) => {
                *bloqueada = v;
                return Saida::Nada;
            }
            MsgCaixa::Aplicar => {
                let v = viewport.map(|id| json!({ "id": id, "escala": escala, "bloqueada": bloqueada }));
                json!({ "acao": "layout_configurar", "de": de, "nome": nome, "papel": papel, "em_pe": em_pe, "viewport": v })
            }
            MsgCaixa::Descartar => json!({ "acao": "layout_apagar", "nome": de }),
            _ => return Saida::Nada,
        };
        match d.motor.estado_de("papel_acao", pedido) {
            Ok(e) => {
                d.aplicar(e);
                if d.estado.aba.is_some() {
                    d.ajustar();
                }
                Saida::Fechar
            }
            Err(e) => Saida::Erro(t(&e)),
        }
    }

    fn update_exportar(&mut self, msg: MsgCaixa, d: &mut Doc) -> Saida {
        let Caixa::Exportar { fontes, do_papel, layouts, papel, papeis, orientacao, orientacoes, cores, escolhidas, .. } = self else { return Saida::Nada };
        match msg {
            MsgCaixa::Papel(p) => *papel = papeis.iter().position(|x| *x == p).unwrap_or(*papel),
            MsgCaixa::Orientacao(o) => *orientacao = orientacoes.iter().position(|x| *x == o).map_or("automatica", |i| ORIENTACOES[i]).to_string(),
            MsgCaixa::Cores(v) => *cores = v,
            MsgCaixa::Fonte(f) => *do_papel = f == fontes[1],
            MsgCaixa::Pagina(i, v) if *do_papel => {
                if let Some(l) = layouts.get_mut(i) {
                    l.1 = v;
                }
            }
            MsgCaixa::Todas(v) if *do_papel => layouts.iter_mut().for_each(|l| l.1 = v),
            MsgCaixa::Pagina(i, v) => {
                if let Some(e) = escolhidas.get_mut(i) {
                    *e = v;
                }
            }
            MsgCaixa::Todas(v) => escolhidas.iter_mut().for_each(|e| *e = v),
            MsgCaixa::Aplicar => {
                let mut p = json!({ "papel": PAPEIS_PDF[*papel], "orientacao": orientacao, "cores": cores });
                if *do_papel {
                    p["layouts"] = json!(layouts.iter().filter(|l| l.1).map(|l| &l.0).collect::<Vec<_>>());
                } else if !escolhidas.is_empty() {
                    p["folhas"] = json!(escolhidas.iter().enumerate().filter(|(_, e)| **e).map(|(i, _)| i).collect::<Vec<_>>());
                }
                return match d.motor.ponte.chamar("documento_exportar_pdf", p.to_string().as_bytes()) {
                    Ok(b) => Saida::ExportarPdf(b),
                    Err(e) => Saida::Erro(e),
                };
            }
            _ => {}
        }
        Saida::Nada
    }

    pub fn view<'a, M: Clone + 'static>(&'a self, f: impl Fn(MsgCaixa) -> M + Copy + 'a, base: Element<'a, M>, janela: pelicano::Size) -> Element<'a, M> {
        let fechar = f(MsgCaixa::Fechar);
        let d = match self {
            Caixa::Unidade { trocar } => {
                let botoes = column(UNIDADES.iter().enumerate().map(|(i, u)| {
                    button(
                        row![
                            text(format!("{}", i + 1)).size(12).color(COR_TEXTO_MUTED()).width(16),
                            column![text(t(&format!("unidade.nomes.{u}"))).size(13).font(Font::SEMIBOLD), text(t(&format!("unidade.uso.{u}"))).size(11).color(COR_TEXTO_MUTED())].spacing(2),
                            pelicano::horizontal_space(),
                            text(t(&format!("unidade.regua.{u}"))).size(11).color(COR_TEXTO_MUTED()),
                        ]
                        .spacing(10)
                        .align(Align::Center),
                    )
                    .width(Length::FILL)
                    .padding([10u16, 12])
                    .style(estilo_botao_secundario)
                    .on_press(f(MsgCaixa::Unidade(u)))
                    .into()
                }))
                .spacing(6);
                let corpo = column![text(t(if *trocar { "unidade.dica" } else { "unidade.corpo" })).size(12), botoes, text(t("unidade.trocarDepois")).size(11).color(COR_TEXTO_MUTED())].spacing(10);
                Dialogo::new(t("unidade.titulo"), corpo).secundario(t("unidade.cancelar"), Some(fechar.clone()))
            }
            Caixa::Confirmar { nome, .. } => Dialogo::new(t("confirmar.titulo"), text(tv("confirmar.corpo", &[("nome", nome)])).size(13))
                .secundario(t("confirmar.cancelar"), Some(fechar.clone()))
                .botao(dialogo::botao_secundario(t("confirmar.descartar"), Some(f(MsgCaixa::Descartar))))
                .primario(t("confirmar.salvar"), Some(f(MsgCaixa::Salvar))),
            Caixa::Perdas { nome, lista, destino, .. } => {
                let itens = column(lista.iter().map(|m| text(format!("• {}", texto_com(&m.chave, &m.vars))).size(12).into())).spacing(4);
                let motivo = t(if destino.is_some() { "perdas.corpo" } else { "perdas.corpoOriginal" }).replace("{nome}", nome);
                let corpo = column![text(motivo).size(13), itens, text(t("perdas.dica")).size(12).color(COR_TEXTO_MUTED())].spacing(10);
                Dialogo::new(t("perdas.titulo"), corpo)
                    .largura(560.0)
                    .secundario(t("confirmar.cancelar"), Some(fechar.clone()))
                    .botao(dialogo::botao_secundario(t("perdas.gravarDxf"), Some(f(MsgCaixa::Descartar))))
                    .primario(t("perdas.salvarFcdz"), Some(f(MsgCaixa::Salvar)))
            }
            Caixa::Hachura { nomes, padroes, padrao, rotulos, escalas, escala, previa, .. } => {
                let atual = padroes.iter().position(|p| p == padrao).map(|i| nomes[i].clone());
                let esc = escalas.iter().position(|(v, _)| (v - escala).abs() < 1e-9).map(|i| rotulos[i].clone());
                let mut corpo = column![text(t("hachura.escolha.corpo")).size(12)].spacing(10);
                if let Some(s) = previa {
                    corpo = corpo.push(svg(s.clone()).width(Length::FILL).height(120));
                }
                corpo = corpo
                    .push(campo(t("hachura.escolha.padrao"), pick_list(nomes, atual, move |s| f(MsgCaixa::Padrao(s))).width(Length::FILL).into()))
                    .push(campo(t("hachura.escolha.escala"), pick_list(rotulos, esc, move |s| f(MsgCaixa::Escala(s))).width(Length::FILL).into()));
                Dialogo::new(t("hachura.escolha.titulo"), corpo).secundario(t("hachura.escolha.cancelar"), Some(fechar.clone())).primario(t("hachura.escolha.aplicar"), Some(f(MsgCaixa::Aplicar)))
            }
            outra => outra.dialogo_folha(f),
        };
        crate::telas::na_janela(d.ao_fechar(fechar), janela).sobre(base)
    }
}

impl Caixa {
    /// Os diálogos de folha e de PDF (a outra metade do `view`).
    fn dialogo_folha<'a, M: Clone + 'static>(&'a self, f: impl Fn(MsgCaixa) -> M + Copy + 'a) -> Dialogo<'a, M> {
        let fechar = f(MsgCaixa::Fechar);
        match self {
            Caixa::FolhaNova { folhas, papel, escala, rotulos, campos, cobrir, com_selecao } => {
                let esc = escala.and_then(|e| folhas.escalas.iter().find(|(v, _)| (v - e).abs() < 1e-9)).map_or_else(|| rotulos[0].clone(), |(_, s)| s.clone());
                let mut corpo = column![
                    text(t("folha.inserir.corpo")).size(12),
                    row![
                        campo(t("folha.inserir.papel"), pick_list(&folhas.papeis, Some(papel.clone()), move |s| f(MsgCaixa::Papel(s))).width(Length::FILL).into()),
                        campo(t("folha.inserir.escala"), pick_list(rotulos, Some(esc), move |s| f(MsgCaixa::Escala(s))).width(Length::FILL).into()),
                    ]
                    .spacing(10),
                    text(t("folha.inserir.carimbo")).size(12).font(Font::SEMIBOLD),
                    campos_do_carimbo(campos, f),
                ]
                .spacing(10);
                if *com_selecao {
                    corpo = corpo.push(checkbox(t("folha.inserir.cobrirSelecao"), *cobrir).on_toggle(move |v| f(MsgCaixa::Cobrir(v))));
                }
                Dialogo::new(t("folha.inserir.titulo"), corpo).largura(620.0).secundario(t("folha.inserir.cancelar"), Some(fechar.clone())).primario(t("folha.inserir.inserir"), Some(f(MsgCaixa::Aplicar)))
            }
            Caixa::FolhaEscala { folhas, rotulos, indice, escala, rotulos_escala } => {
                let corpo: Element<'a, M> = if folhas.folhas.is_empty() {
                    text(t("folha.escala.semFolhas")).size(12).into()
                } else {
                    let esc = escala.and_then(|e| folhas.escalas.iter().find(|(v, _)| (v - e).abs() < 1e-9)).map(|(_, s)| s.clone());
                    column![
                        text(t("folha.escala.corpo")).size(12),
                        campo(t("folha.escala.qual"), pick_list(rotulos, rotulos.get(*indice).cloned(), move |s| f(MsgCaixa::Folha(s))).width(Length::FILL).into()),
                        campo(t("folha.escala.escala"), pick_list(rotulos_escala, esc, move |s| f(MsgCaixa::Escala(s))).width(Length::FILL).into()),
                    ]
                    .spacing(10)
                    .into()
                };
                let tem = !folhas.folhas.is_empty();
                Dialogo::new(t("folha.escala.titulo"), corpo)
                    .secundario(t("folha.escala.fechar"), Some(fechar.clone()))
                    .botao(dialogo::botao_secundario(t("folha.escala.ajustar"), tem.then(|| f(MsgCaixa::Ajustar))))
                    .primario(t("folha.escala.aplicar"), tem.then(|| f(MsgCaixa::Aplicar)))
            }
            Caixa::Layout { nome, papel, papeis, em_pe, orientacoes, viewport, escala, escalas, rotulos, bloqueada, unico, .. } => {
                let orientacao = orientacoes[usize::from(*em_pe)].clone();
                let atual = escala.and_then(|e| escalas.iter().find(|(v, _)| (v - e).abs() < 1e-9)).map_or_else(|| rotulos[0].clone(), |(_, s)| s.clone());
                let mut corpo = column![
                    campo(t("papel.nome"), text_input("", nome).size(12).on_input(move |s| f(MsgCaixa::Campo("nome", s))).on_submit(f(MsgCaixa::Aplicar)).into()),
                    row![
                        campo(t("papel.papel"), pick_list(papeis, Some(papel.clone()), move |s| f(MsgCaixa::Papel(s))).width(Length::FILL).into()),
                        campo(t("papel.orientacao"), pick_list(orientacoes, Some(orientacao), move |s| f(MsgCaixa::Orientacao(s))).width(Length::FILL).into()),
                    ]
                    .spacing(10),
                ]
                .spacing(10);
                if viewport.is_some() {
                    corpo = corpo
                        .push(campo(t("papel.escala"), pick_list(rotulos, Some(atual), move |s| f(MsgCaixa::Escala(s))).width(Length::FILL).into()))
                        .push(checkbox(t("papel.travar"), *bloqueada).on_toggle(move |v| f(MsgCaixa::Cobrir(v))))
                        .push(text(t("papel.comoMover")).size(12).color(COR_TEXTO_MUTED()));
                }
                Dialogo::new(t("papel.configurar"), corpo)
                    .secundario(t("exportar.cancelar"), Some(fechar.clone()))
                    .botao(dialogo::botao_secundario(t("papel.apagar"), (!unico).then(|| f(MsgCaixa::Descartar))))
                    .primario(t("papel.aplicar"), Some(f(MsgCaixa::Aplicar)))
            }
            Caixa::Carimbo { folhas, rotulos, indice, campos } => {
                let corpo: Element<'a, M> = if folhas.folhas.is_empty() {
                    text(t("folha.escala.semFolhas")).size(12).into()
                } else {
                    column![
                        text(t("folha.carimbo.corpo")).size(12),
                        campo(t("folha.escala.qual"), pick_list(rotulos, rotulos.get(*indice).cloned(), move |s| f(MsgCaixa::Folha(s))).width(Length::FILL).into()),
                        campos_do_carimbo(campos, f),
                    ]
                    .spacing(10)
                    .into()
                };
                Dialogo::new(t("folha.carimbo.titulo"), corpo)
                    .largura(620.0)
                    .secundario(t("folha.carimbo.cancelar"), Some(fechar.clone()))
                    .primario(t("folha.carimbo.salvar"), (!folhas.folhas.is_empty()).then(|| f(MsgCaixa::Aplicar)))
            }
            Caixa::Exportar { .. } => self.dialogo_exportar(f),
            _ => Dialogo::new(String::new(), text("")),
        }
    }
}

impl Caixa {
    fn dialogo_exportar<'a, M: Clone + 'static>(&'a self, f: impl Fn(MsgCaixa) -> M + Copy + 'a) -> Dialogo<'a, M> {
        let Caixa::Exportar { fontes, do_papel, layouts, perdas, paginas, papel, papeis, orientacao, orientacoes, cores, escolhidas } = self else { return Dialogo::new(String::new(), text("")) };
        let ori = ORIENTACOES.iter().position(|o| o == orientacao).map(|i| orientacoes[i].clone());
        let mut corpo = column![text(t("exportar.corpo")).size(12)].spacing(10);
        if !layouts.is_empty() {
            corpo = corpo.push(campo(t("exportar.fonte"), pick_list(fontes, Some(fontes[usize::from(*do_papel)].clone()), move |s| f(MsgCaixa::Fonte(s))).width(Length::FILL).into()));
        }
        if *do_papel {
            corpo = corpo.push(text(t("exportar.papelDoLayout")).size(12).color(COR_TEXTO_MUTED()));
        } else {
            corpo = corpo.push(
                row![
                    campo(t("exportar.papel"), pick_list(papeis, papeis.get(*papel).cloned(), move |s| f(MsgCaixa::Papel(s))).width(Length::FILL).into()),
                    // No papel da própria folha não há o que girar.
                    if PAPEIS_PDF[*papel] == "AUTO" { pelicano::horizontal_space().into() } else { campo(t("exportar.orientacao"), pick_list(orientacoes, ori, move |s| f(MsgCaixa::Orientacao(s))).width(Length::FILL).into()) },
                ]
                .spacing(10),
            );
        }
        for (chave, n) in [("exportar.semImagem", perdas.0), ("exportar.semLetra", perdas.1)] {
            if n > 0 {
                corpo = corpo.push(dialogo::aviso("alert-triangle", tv(chave, &[("n", &n.to_string())])));
            }
        }
        let marcas: Vec<(String, bool)> = if *do_papel { layouts.clone() } else { escolhidas.iter().enumerate().map(|(i, e)| (tv("exportar.folha", &[("n", &(i + 1).to_string())]), *e)).collect() };
        if marcas.is_empty() {
            corpo = corpo.push(text(t("exportar.semFolhas")).size(12).color(COR_TEXTO_MUTED()));
        } else {
            let todas = row![
                text(t(if *do_papel { "exportar.layouts" } else { "exportar.folhas" })).size(12).font(Font::SEMIBOLD),
                button(text(t("exportar.todas")).size(11)).style(estilo_botao_pequeno(false)).on_press(f(MsgCaixa::Todas(true))),
                button(text(t("exportar.nenhuma")).size(11)).style(estilo_botao_pequeno(false)).on_press(f(MsgCaixa::Todas(false))),
            ]
            .spacing(8)
            .align(Align::Center);
            let lista = row(marcas.iter().enumerate().map(|(i, (nome, e))| checkbox(nome.clone(), *e).on_toggle(move |v| f(MsgCaixa::Pagina(i, v))).into())).spacing(12);
            corpo = corpo.push(todas).push(pelicano::scrollable(lista).direction(pelicano::Direction::Horizontal).height(34));
        }
        corpo = corpo.push(checkbox(t("exportar.cores"), *cores).on_toggle(move |v| f(MsgCaixa::Cores(v))));
        let alguma = (!*do_papel && *paginas == 0) || marcas.iter().any(|(_, e)| *e);
        Dialogo::new(t("exportar.titulo"), corpo).largura(560.0).secundario(t("exportar.cancelar"), Some(f(MsgCaixa::Fechar))).primario(t("exportar.exportar"), alguma.then(|| f(MsgCaixa::Aplicar)))
    }
}

fn campo<'a, M: 'a>(rotulo: String, controle: Element<'a, M>) -> Element<'a, M> {
    column![text(rotulo).size(11).color(COR_TEXTO_MUTED()), controle].spacing(3).width(Length::FILL).into()
}

fn campos_do_carimbo<'a, M: Clone + 'static>(campos: &'a Value, f: impl Fn(MsgCaixa) -> M + Copy + 'a) -> Element<'a, M> {
    let caixa = |nome: &'static str, chave: &str| -> Element<'a, M> {
        let valor = campos[nome].as_str().unwrap_or("");
        campo(t(&format!("folha.inserir.{chave}")), text_input("", valor).size(12).on_input(move |s| f(MsgCaixa::Campo(nome, s))).into())
    };
    let pares = CAMPOS.chunks(2).map(|par| row(par.iter().map(|(n, c)| caixa(n, c))).spacing(10).into());
    let divisoria = checkbox(t("folha.inserir.divisoria"), campos["divisoria"].as_bool().unwrap_or(false)).on_toggle(move |v| f(MsgCaixa::Divisoria(v)));
    column(pares).push(divisoria).spacing(8).into()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn exportar_com_folha_inserida_ja_vem_no_papel_dela() {
        let mut d = Doc::novo(crate::idioma::para_o_motor(&Default::default()), &crate::config::Config::default(), "x".into(), true);
        d.pedir("documento_novo", json!({ "unidade": "m" }));
        d.pedir("linha_criar", json!({ "a": { "x": 0, "y": 0 }, "b": { "x": 10, "y": 8 } }));
        let papel = |c: &Caixa| match c {
            Caixa::Exportar { papel, .. } => PAPEIS_PDF[*papel],
            _ => "",
        };
        let sem_folha = Caixa::exportar(&mut d).unwrap();
        assert_eq!(papel(&sem_folha), "A3", "sem folha, o de sempre");
        assert!(matches!(sem_folha, Caixa::Exportar { paginas: 0, .. }), "não inventa uma Folha 1");
        d.motor.json::<Value>("folha_inserir", json!({ "papel": "A1", "escala": 50.0 })).unwrap();
        let mut c = Caixa::exportar(&mut d).unwrap();
        assert_eq!(papel(&c), "AUTO");
        let Saida::ExportarPdf(pdf) = c.update(MsgCaixa::Aplicar, Some(&mut d)) else { panic!("não exportou") };
        assert!(String::from_utf8_lossy(&pdf).contains("MediaBox [0 0 2383.937 1683.78]"), "a página é a A1");
        c.update(MsgCaixa::Papel("A4".into()), Some(&mut d));
        assert_eq!(papel(&c), "A4");
    }

    #[test]
    fn com_um_layout_na_tela_exporta_ele_no_papel_dele_e_todas_da_uma_pagina_por_layout() {
        let mut d = crate::papel::testes::no_layout();
        let paginas = |c: &mut Caixa, d: &mut Doc| {
            let Saida::ExportarPdf(pdf) = c.update(MsgCaixa::Aplicar, Some(d)) else { panic!("não exportou") };
            String::from_utf8_lossy(&pdf).matches("/MediaBox [0 0 841.89 595.276]").count()
        };
        let mut c = Caixa::exportar(&mut d).unwrap();
        assert_eq!(paginas(&mut c, &mut d), 1, "só o que está na tela, em A4 deitado");
        c.update(MsgCaixa::Todas(true), Some(&mut d));
        assert_eq!(paginas(&mut c, &mut d), 2);
        c.update(MsgCaixa::Fonte(t("exportar.doModelo")), Some(&mut d));
        c.update(MsgCaixa::Papel("A3".into()), Some(&mut d));
        assert_eq!(paginas(&mut c, &mut d), 0, "o desenho do Modelo no A3");
        d.pedir("layout_alternar", json!({ "nome": "modelo" }));
        assert!(matches!(Caixa::exportar(&mut d).unwrap(), Caixa::Exportar { do_papel: false, .. }));
    }
}
