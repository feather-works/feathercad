//! A fiação (o antigo `src/ui/app.ts`): as abas de desenho (cada uma com o próprio motor e o próprio Ctrl+Z), as janelas
//! (caixas, camadas, propriedades, configurações, Monitor) e o caminho de cada gesto até o motor. A tela está em `telas.rs`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use feather_ui::janelas::Janelas;
use feather_ui::monitor::{self, Monitor, Nivel};
use feather_ui::opiniao::{self, Opiniao};
use feather_ui::tema::*;
use feathercad_io::Formato;
use pelicano::{Event, Image, Key, Modifiers, NamedKey, Point, ResizeDirection, Size, Subscription, Task, Theme, WindowCmd, WindowId};
use serde_json::json;

use crate::area::EventoArea;
use crate::caixas::{Caixa, Depois, MsgCaixa, Saida};
use crate::camadas::{Camadas, MsgCamadas};
use crate::config::Config;
use crate::configuracoes::{self, Configuracoes, MsgConfig};
use crate::doc::{Doc, FATOR_DO_ZOOM};
use crate::faixa::Pedido;
use crate::idioma::{t, texto_com, tv};
use crate::inicio::{Inicio, MsgInicio};
use crate::mcp_vivo::{self, PedidoMcp, Vivo};
use crate::motor::{ItemDeMenu, Mensagem};
use crate::propriedades::{MsgProps, Propriedades};
use crate::{arquivos, recuperacao};

pub const ID_COMANDO: &str = "linha-de-comando";
pub const ID_LAYOUTS: &str = "layouts";
/// A IA conta como "trabalhando" por este tempo depois da última ferramenta.
pub const IA_ATIVA_POR: Duration = Duration::from_secs(4);
/// Quanto tempo um aviso fica na tela; o de erro fica mais, que ele diz o que fazer ou onde está a cópia.
const AVISO_POR: Duration = Duration::from_secs(6);
const ERRO_POR: Duration = Duration::from_secs(15);
/// De quanto em quanto tempo os desenhos por salvar ganham cópia de recuperação.
const COPIAR_A_CADA: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Janela {
    Monitor,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Janela(WindowCmd),
    Puxar(ResizeDirection),
    Maximizada(bool),
    Tamanho(Size),
    Fechar,
    FecharAuxiliar(WindowId),
    JanelaAux(WindowId, WindowCmd),
    Area(EventoArea),
    Faixa(Pedido),
    Digitando(String),
    Enviar,
    /// Um pedido sem corpo que devolve o estado (`desfazer`, `refazer`, `cancelar`).
    Simples(&'static str),
    Interruptor(&'static str),
    Fundo(&'static str),
    OrtoAngulo(String),
    SnapModo(String, bool),
    AlternarSnapModos,
    MenuItem(String),
    FecharMenu,
    Tecla(Key, Modifiers),
    /// Esc com o foco na linha de comando (o campo o consome só para largar o foco).
    EscNoComando,
    /// O foco pode ter saído da linha de comando.
    SaiuDoComando,
    Mods(Modifiers),
    PedirNovo,
    Abrir(Option<PathBuf>),
    Salvar { como: bool, formato: Option<Formato> },
    /// A resposta do "Salvar como" da aba de id dado (cada janela leva o seu: duas abertas não trocam de desenho).
    Destino(u64, Option<(PathBuf, Formato)>),
    PdfDestino(Option<PathBuf>),
    Aba(usize),
    FecharAba(usize),
    Inicio,
    Caixa(MsgCaixa),
    Camadas(MsgCamadas),
    Props(MsgProps),
    Config(MsgConfig),
    Pagina(MsgInicio),
    Mcp(PedidoMcp),
    Monitor(monitor::Evento),
    Tique,
    /// O arrasto da vista tem quadro atrasado (ver `Doc::em_dia`).
    QuadroDoArrasto,
    Imagem(String, Option<(u32, u32, Vec<u8>)>),
    Tema,
    Vista(f64, f64),
    Zoom(f32),
    Ajustar,
    Espaco(String),
    NovoLayout,
    /// Abre a janela de configurar o layout da tela.
    ConfigurarLayout,
    /// Entra na viewport escolhida (ou na primeira), ou volta à folha.
    Viewport,
    MolduraNova,
    MolduraApagar,
    Fita(MsgProps),
    CamadaAtual(String),
    CamadaChave(&'static str),
    /// A cópia de recuperação terminou de gravar.
    Copiado(recuperacao::Gravadas),
    Opiniao(opiniao::Msg),
    /// O abridor do sistema terminou: o endereço, se nada abriu.
    EnderecoAberto(Option<String>),
}

impl From<EventoArea> for Msg {
    fn from(e: EventoArea) -> Msg {
        Msg::Area(e)
    }
}

pub struct App {
    pub config: Config,
    pub docs: Vec<Doc>,
    /// A aba de desenho ativa; `None` = a página inicial.
    pub ativa: Option<usize>,
    /// O desenho sem aba (página inicial): é nele que a IA começa quando não há nenhum aberto.
    pub vazio: Doc,
    contador: usize,
    pub inicio: Inicio,
    pub caixa: Option<Caixa>,
    pub camadas: Option<Camadas>,
    pub props: Option<Propriedades>,
    pub configuracoes: Option<Configuracoes>,
    /// O "Enviar opinião" aberto.
    pub opiniao: Option<Opiniao>,
    pub menu: Option<(Point, Vec<ItemDeMenu>)>,
    pub snap_modos_aberto: bool,
    pub comando: String,
    /// O foco está na linha de comando (o pelicano não diz: sabe-se pelo que se digita e se clica).
    no_comando: bool,
    pub aba_faixa: usize,
    /// O painel recolhido da faixa que está aberto, e onde cada painel ficou.
    pub painel_faixa: Option<usize>,
    pub lugares_faixa: crate::faixa::Lugares,
    pub maximizada: bool,
    pub tamanho_janela: Size,
    mods: Modifiers,
    vivo: Vivo,
    pub ia_em: Option<Instant>,
    pub avisos: Vec<(String, bool, Instant)>,
    pub monitor: Monitor,
    pub janelas: Janelas<Janela>,
    pub imagens: HashMap<String, Option<Image>>,
    /// O que continua depois de salvar (fechar aba ou sair, vindo do "Salvar alterações?").
    pendente: Option<Depois>,
    /// A aba (`Doc::id`) cuja caixa "Salvar como" está aberta: o arquivo escolhido é dela, não da aba ativa.
    pdf: Option<Vec<u8>>,
    pub claro: bool,
    pub angulos: Vec<String>,
    /// O resumo das propriedades para as listas da faixa (cor, espessura, tipo), sempre em dia.
    pub fita: Propriedades,
    /// As camadas para a lista "camada atual" da faixa.
    pub camadas_fita: Vec<crate::camadas::Linha>,
    pub nomes_camadas: Vec<String>,
    versao_fita: Option<(u64, u64)>,
    /// Os desenhos com cópia de recuperação no disco: `Doc::id` → a versão copiada.
    copias: HashMap<u64, u64>,
    /// Os que voltaram de uma queda e ainda não têm cópia nova: até lá as da queda ficam.
    recuperados: Vec<u64>,
    copiando: bool,
    ultima_copia: Option<Instant>,
    avisou_copia: bool,
}

impl App {
    pub fn novo(arquivos: Vec<String>) -> (App, Task<Msg>) {
        let mut config = Config::carregar();
        crate::idioma::escolher(config.idioma.as_deref());
        crate::idioma::ligar_feather_ui();
        // Quem abriu um arquivo veio trabalhar: a pergunta espera uma abertura na página inicial. Sem conseguir gravar a
        // conta, não pergunta: perguntaria de novo a cada abertura. Depois de uma queda, também espera a próxima.
        let recolhido = recuperacao::recolher();
        let sem_desenho = arquivos.is_empty() && recolhido.desenhos.is_empty() && recolhido.puladas.is_empty();
        let perguntar = sem_desenho && opiniao::ao_abrir(&mut config.aberturas);
        let gravou = sem_desenho && config.gravar().is_ok();
        let claro = config.claro();
        definir_tema(!claro, config.acento);
        let vazio = Doc::novo(crate::idioma::para_o_motor(&config.apelidos), &config, t("app.semTitulo"), claro);
        let mut monitor = Monitor::novo("FeatherCAD");
        monitor.registrar(Nivel::Info, "FeatherCAD", &format!("FeatherCAD {} iniciado", env!("CARGO_PKG_VERSION")));
        let app = App {
            angulos: configuracoes::ANGULOS_DO_ORTO.iter().map(|g| format!("{g}°")).collect(),
            config,
            docs: Vec::new(),
            ativa: None,
            vazio,
            contador: 1,
            inicio: Inicio::novo(),
            caixa: None,
            camadas: None,
            props: None,
            configuracoes: None,
            opiniao: (perguntar && gravou).then(nova_opiniao),
            menu: None,
            snap_modos_aberto: false,
            comando: String::new(),
            no_comando: false,
            aba_faixa: 0,
            painel_faixa: None,
            lugares_faixa: Default::default(),
            maximizada: false,
            tamanho_janela: Size::new(1360.0, 860.0),
            mods: Modifiers::empty(),
            vivo: Vivo::default(),
            ia_em: None,
            avisos: Vec::new(),
            monitor,
            janelas: {
                let mut j = Janelas::default();
                j.principal = Some(WindowId::MAIN);
                j
            },
            imagens: HashMap::new(),
            pendente: None,
            pdf: None,
            claro,
            fita: Propriedades::vazia(),
            camadas_fita: Vec::new(),
            nomes_camadas: Vec::new(),
            versao_fita: None,
            copias: HashMap::new(),
            recuperados: Vec::new(),
            copiando: false,
            ultima_copia: None,
            avisou_copia: false,
        };
        let abrir = arquivos.into_iter().map(|a| Task::done(Msg::Abrir(Some(a.into()))));
        let mut app = app;
        app.receber_recuperados(recolhido.desenhos);
        for p in recolhido.puladas {
            app.avisar(tv("recuperacao.pulada", &[("pasta", &p.to_string_lossy())]), true);
        }
        let miniaturas = app.pedir_miniaturas();
        (app, Task::batch(abrir.chain([miniaturas])))
    }

    // ---------------------------------------------------------------- abas

    pub fn doc(&self) -> Option<&Doc> {
        self.ativa.and_then(|i| self.docs.get(i))
    }

    pub fn doc_mut(&mut self) -> Option<&mut Doc> {
        self.ativa.and_then(|i| self.docs.get_mut(i))
    }

    fn doc_novo(&mut self) -> Doc {
        let nome = format!("{} {}", t("app.semTitulo"), self.contador);
        self.contador += 1;
        Doc::novo(crate::idioma::para_o_motor(&self.config.apelidos), &self.config, nome, self.claro)
    }

    fn ativar(&mut self, i: Option<usize>) {
        self.ativa = i.filter(|i| *i < self.docs.len());
        self.menu = None;
        // Uma caixa aberta (carimbo, escala, hachura, PDF…) foi preenchida para a aba de antes: não vale para esta.
        if let Some(Caixa::Perdas { .. }) = self.caixa.take() {
            self.pendente = None; // sem resposta, o "salvar e fechar" que esperava por ela não acontece
        }
        self.camadas = None;
        if self.ativa.is_none() {
            self.props = None;
            self.inicio.recarregar();
        }
        if let (Some(p), Some(d)) = (self.props.as_mut(), self.ativa.and_then(|i| self.docs.get_mut(i))) {
            p.recarregar(d);
        }
    }

    fn acrescentar(&mut self, d: Doc) {
        self.docs.push(d);
        self.ativar(Some(self.docs.len() - 1));
    }

    fn remover_aba(&mut self, i: usize) {
        if i >= self.docs.len() {
            return;
        }
        self.docs.remove(i);
        let proxima = match self.ativa {
            Some(a) if a == i => (!self.docs.is_empty()).then(|| i.min(self.docs.len() - 1)),
            Some(a) if a > i => Some(a - 1),
            outra => outra,
        };
        self.ativar(proxima);
    }

    /// Fecha a aba; se o desenho tem alterações, pergunta antes.
    fn pedir_fechar_aba(&mut self, i: usize) {
        match self.docs.get(i) {
            Some(d) if d.estado.sujo => {
                self.ativar(Some(i));
                self.caixa = Some(Caixa::Confirmar { nome: self.docs[i].nome(), depois: Depois::FecharAba(self.docs[i].id) });
            }
            Some(_) => self.remover_aba(i),
            None => {}
        }
    }

    /// Sair: pergunta por cada desenho com alterações, um de cada vez; sem nenhum, fecha.
    fn continuar_saida(&mut self) -> Task<Msg> {
        match self.docs.iter().position(|d| d.estado.sujo) {
            Some(i) => {
                self.ativar(Some(i));
                self.caixa = Some(Caixa::Confirmar { nome: self.docs[i].nome(), depois: Depois::Sair(self.docs[i].id) });
                Task::none()
            }
            None => {
                let _ = self.config.gravar();
                recuperacao::apagar_tudo();
                mcp_vivo::encerrar();
                Task::window(WindowCmd::Close)
            }
        }
    }

    fn indice_do(&self, id: u64) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    fn confirmado(&mut self, depois: Depois, salvar: bool) -> Task<Msg> {
        self.caixa = None;
        let (Depois::FecharAba(id) | Depois::Sair(id)) = depois;
        let Some(i) = self.indice_do(id) else { return Task::none() };
        if salvar {
            self.pendente = Some(depois);
            return self.salvar_aba(i, false, None);
        }
        // Descartar fecha a aba na hora: só marcar como salva deixava a aba aberta (se a saída fosse cancelada
        // na aba seguinte) pronta para fechar depois sem perguntar.
        self.remover_aba(i);
        match depois {
            Depois::FecharAba(_) => Task::none(),
            Depois::Sair(_) => self.continuar_saida(),
        }
    }

    /// O "Salvar como" desta aba foi cancelado: o que esperava por ele (fechar, sair) não acontece.
    fn largar_pendente_de(&mut self, id: u64) {
        if matches!(self.pendente, Some(Depois::FecharAba(p) | Depois::Sair(p)) if p == id) {
            self.pendente = None;
        }
    }

    /// Depois de gravar a aba `id`: segue o que esperava por ela. O pendente de outra aba (que ainda está no
    /// "Salvar como") fica: fechar aquela aba agora a jogaria fora sem salvar.
    fn depois_de_salvar(&mut self, id: u64) -> Task<Msg> {
        if !matches!(self.pendente, Some(Depois::FecharAba(p) | Depois::Sair(p)) if p == id) {
            return Task::none();
        }
        match self.pendente.take() {
            Some(Depois::FecharAba(id)) => {
                if let Some(i) = self.indice_do(id) {
                    self.remover_aba(i);
                }
                Task::none()
            }
            Some(Depois::Sair(_)) => self.continuar_saida(),
            None => Task::none(),
        }
    }

    // ---------------------------------------------------------------- avisos e registro

    pub fn avisar(&mut self, texto: String, erro: bool) {
        self.monitor.registrar(if erro { Nivel::Erro } else { Nivel::Info }, "FeatherCAD", &texto);
        self.avisos.push((texto, erro, Instant::now()));
        if self.avisos.len() > 4 {
            self.avisos.remove(0);
        }
    }

    /// Erros que o motor deixou no desenho ativo viram aviso.
    fn recolher_erros(&mut self) {
        let erro = self.doc_mut().and_then(|d| d.erro.take()).or_else(|| self.vazio.erro.take());
        if let Some(e) = erro {
            self.avisar(e, true);
        }
    }

    // ---------------------------------------------------------------- arquivos

    fn abrir(&mut self, caminho: PathBuf) -> Task<Msg> {
        // Já aberto: só vai para a aba dele.
        let alvo = caminho.canonicalize().unwrap_or_else(|_| caminho.clone());
        if let Some(i) = self.docs.iter().position(|d| d.estado.arquivo.as_ref().is_some_and(|a| PathBuf::from(&a.caminho).canonicalize().unwrap_or_default() == alvo)) {
            self.ativar(Some(i));
            return Task::none();
        }
        let mut d = self.doc_novo();
        match arquivos::abrir(&mut d.motor, &caminho) {
            Ok(e) => {
                d.visto = std::fs::metadata(&caminho).and_then(|m| m.modified()).ok();
                d.dxf_perderia = arquivos::dxf_perderia(&caminho, &e);
                let avisos: Vec<String> = e.avisos_do_arquivo.iter().map(|m| texto_com(&m.chave, &m.vars)).collect();
                d.aplicar(e);
                d.ajustar();
                let conferir = Formato::da_extensao(&caminho.extension().unwrap_or_default().to_string_lossy()).filter(|f| f.eh_dxf()).and_then(|_| feathercad_io::conferir_unidade(d.motor.ponte.documento_mut()));
                // Uma aba "Sem título" intocada é trocada pelo arquivo aberto.
                let trocar = self.docs.len() == 1 && self.docs[0].estado.arquivo.is_none() && !self.docs[0].estado.sujo && !self.docs[0].estado.pode_desfazer;
                if trocar {
                    self.docs.clear();
                }
                self.acrescentar(d);
                match avisos.as_slice() {
                    [] => {}
                    [um] => self.avisar(um.clone(), false),
                    _ => self.avisar(tv("aviso.resumo", &[("n", &avisos.len().to_string())]), false),
                }
                if let Some(m) = conferir {
                    self.avisar(texto_com(&m.chave, &m.vars), false);
                }
                if self.ativa.is_some_and(|_| self.doc().is_some_and(|d| d.estado.unidade.is_none())) {
                    self.caixa = Some(Caixa::Unidade { trocar: true });
                }
            }
            Err(e) => self.avisar(tv("erro.abrir", &[("motivo", &e)]), true),
        }
        self.inicio.recarregar();
        self.carregar_imagens()
    }

    fn salvar(&mut self, como: bool, formato: Option<Formato>) -> Task<Msg> {
        match self.ativa {
            Some(i) => self.salvar_aba(i, como, formato),
            None => {
                self.pendente = None;
                Task::none()
            }
        }
    }

    fn salvar_aba(&mut self, i: usize, como: bool, formato: Option<Formato>) -> Task<Msg> {
        let padrao_config = Formato::da_extensao(&self.config.formato).unwrap_or(Formato::Dxf);
        let Some(d) = self.docs.get(i) else {
            self.pendente = None;
            return Task::none();
        };
        let atual = d.estado.arquivo.clone();
        let padrao = formato.or_else(|| atual.as_ref().and_then(|a| Formato::de_nome(&a.formato))).unwrap_or(padrao_config);
        if let (false, Some(a)) = (como, &atual) {
            let caminho = PathBuf::from(&a.caminho);
            // Ctrl+S sobre um DXF que perdeu algo ao abrir: gravar por cima jogaria fora para sempre o que o app não lê.
            // Diz o que se perde e, se a pessoa quiser o DXF, pede outro nome.
            if d.dxf_perderia {
                return self.perguntar_perdas(i, caminho, padrao, true);
            }
            return self.gravar_em(i, caminho, padrao);
        }
        let id = d.id;
        let base = atual.as_ref().map_or_else(|| d.nome(), |a| std::path::Path::new(&a.nome).file_stem().map_or_else(|| "desenho".into(), |s| s.to_string_lossy().into_owned()));
        // O DXF que perderia algo e o R12 ganham outro nome: aceitar a sugestão não cai em cima do original.
        let sufixo = match padrao {
            Formato::DxfR12 if !base.ends_with("-R12") => "-R12",
            Formato::Dxf if d.dxf_perderia => "-FeatherCAD",
            _ => "",
        };
        let nome = format!("{base}{sufixo}.{}", padrao.extensao());
        let pasta = atual.map(|a| PathBuf::from(a.caminho)).or_else(|| arquivos::pasta_padrao().map(|p| p.join("x")));
        Task::perform(arquivos::escolher_para_salvar(pasta, nome, padrao), move |r| Msg::Destino(id, r))
    }

    fn gravar_em(&mut self, i: usize, caminho: PathBuf, formato: Formato) -> Task<Msg> {
        let Some(d) = self.docs.get_mut(i) else { return Task::none() };
        let id = d.id;
        let bytes = d.motor.gravar(formato.nome());
        let perdas = if formato.eh_dxf() { Self::perdas_do_dxf(d, &caminho) } else { Vec::new() };
        if bytes.is_ok() && perdas.iter().any(|m| quantos(m) > d.perdas_aceitas.get(&m.chave).copied().unwrap_or(0)) {
            return self.perguntar_perdas(i, caminho, formato, false);
        }
        match bytes.and_then(|b| arquivos::escrever(&mut d.motor, &caminho, formato, &b)) {
            Ok(e) => {
                d.incompleto = !perdas.is_empty();
                if !formato.eh_dxf() {
                    d.perdas_aceitas.clear();
                }
                d.visto = std::fs::metadata(&caminho).and_then(|m| m.modified()).ok();
                d.avisou_conflito = false;
                d.dxf_perderia = false;
                d.aplicar(e);
                self.inicio.recarregar();
                self.depois_de_salvar(id)
            }
            Err(e) => {
                self.largar_pendente_de(id);
                self.avisar(tv("erro.salvar", &[("motivo", &e)]), true);
                Task::none()
            }
        }
    }

    /// O que some ao gravar o desenho em DXF neste caminho: o que a versão gravada não guarda e, por cima do original
    /// que abriu com avisos, também o que o app não leu dele. Vale logo depois de `Motor::gravar`.
    fn perdas_do_dxf(d: &mut Doc, caminho: &std::path::Path) -> Vec<Mensagem> {
        let mut perdas = Vec::new();
        let original = d.estado.arquivo.as_ref().map(|a| PathBuf::from(&a.caminho));
        let mesmo = |o: &PathBuf| o == caminho || o.canonicalize().ok().is_some_and(|o| Some(o) == caminho.canonicalize().ok());
        if d.dxf_perderia && original.as_ref().is_some_and(mesmo) {
            perdas.extend(d.estado.avisos_do_arquivo.iter().cloned());
        }
        perdas.extend(d.motor.ponte.avisos_da_gravacao().iter().map(|m| Mensagem { chave: m.chave.clone(), vars: m.vars.clone() }));
        perdas
    }

    /// Mostra o que o DXF perde ANTES de gravar. `original`: é o Ctrl+S sobre o arquivo que o app não leu inteiro.
    fn perguntar_perdas(&mut self, i: usize, caminho: PathBuf, formato: Formato, original: bool) -> Task<Msg> {
        let pendente = self.pendente;
        self.ativar(Some(i));
        self.pendente = pendente;
        let Some(d) = self.docs.get_mut(i) else { return Task::none() };
        if original {
            if let Err(e) = d.motor.gravar(formato.nome()) {
                let id = d.id;
                self.largar_pendente_de(id);
                self.avisar(tv("erro.salvar", &[("motivo", &e)]), true);
                return Task::none();
            }
        }
        let lista = Self::perdas_do_dxf(d, &caminho);
        d.motor.ponte.avisos_da_gravacao().clear(); // nada foi ao disco: não são avisos deste arquivo
        let nome = caminho.file_name().map_or_else(|| d.nome(), |n| n.to_string_lossy().into_owned());
        self.caixa = Some(Caixa::Perdas { id: d.id, nome, lista, destino: (!original).then_some(caminho), formato });
        Task::none()
    }

    fn perdas_respondidas(&mut self, em_fcdz: bool) -> Task<Msg> {
        let Some(Caixa::Perdas { id, lista, destino, formato, .. }) = self.caixa.take() else { return Task::none() };
        let Some(i) = self.indice_do(id) else { return Task::none() };
        if em_fcdz {
            return self.salvar_aba(i, true, Some(Formato::Fcdz));
        }
        self.docs[i].perdas_aceitas = lista.iter().map(|m| (m.chave.clone(), quantos(m))).collect();
        match destino {
            Some(c) => self.gravar_em(i, c, formato),
            None => self.salvar_aba(i, true, Some(formato)),
        }
    }

    /// O "Salvar como" foi cancelado: o que esperava por ele não acontece, e o que se aceitou perder nele não vale.
    fn destino_cancelado(&mut self, id: u64) {
        self.largar_pendente_de(id);
        if let Some(d) = self.docs.iter_mut().find(|d| d.id == id && d.dxf_perderia) {
            d.perdas_aceitas.clear();
        }
    }

    /// O arquivo do desenho ativo mudou no disco (outro programa, o MCP fora do app)? Sem alterações aqui, recarrega;
    /// com alterações, nada se perde: avisa uma vez.
    fn vigiar_disco(&mut self) {
        let Some(d) = self.doc_mut() else { return };
        if d.estado.ferramenta != "nenhuma" || d.estado.arrastando {
            return;
        }
        let Some(a) = d.estado.arquivo.clone() else { return };
        let caminho = PathBuf::from(&a.caminho);
        let Some(agora) = std::fs::metadata(&caminho).and_then(|m| m.modified()).ok() else { return };
        if d.visto.is_none() || d.visto == Some(agora) {
            d.visto = d.visto.or(Some(agora));
            return;
        }
        if d.estado.sujo || d.incompleto {
            if !d.avisou_conflito {
                d.avisou_conflito = true;
                self.avisar(tv("erro.mudouNoDisco", &[("nome", &a.nome)]), true);
            }
            return;
        }
        d.visto = Some(agora);
        d.avisou_conflito = false;
        let r = std::fs::read(&caminho).map_err(|e| e.to_string()).and_then(|b| d.motor.abrir(&b)).and_then(|_| {
            d.motor.estado_de("documento_arquivo_definir", json!({ "caminho": a.caminho, "formato": a.formato, "salvo": false }))
        });
        match r {
            // O arquivo novo pode ser de outra versão (salvo no AutoCAD em R2018, por exemplo): a regra do Ctrl+S muda junto.
            Ok(e) => {
                d.perdas_aceitas.clear();
                d.dxf_perderia = arquivos::dxf_perderia(std::path::Path::new(&caminho), &e);
                d.invalidar();
            }
            Err(e) => self.avisar(e, true),
        }
    }

    // ---------------------------------------------------------------- imagens e miniaturas

    /// Pede em segundo plano as imagens do quadro que ainda não foram lidas.
    fn carregar_imagens(&mut self) -> Task<Msg> {
        let Some(d) = self.doc() else { return Task::none() };
        let faltam: Vec<String> = d.cena.imagens.iter().chain(d.papel.imagens()).map(|i| i.caminho.clone()).filter(|c| !self.imagens.contains_key(c)).collect();
        for c in &faltam {
            self.imagens.insert(c.clone(), None);
        }
        Task::batch(faltam.into_iter().map(|c| {
            Task::perform(
                async move {
                    let img = feathercad_io::figura::bytes(&c).and_then(|b| image::load_from_memory(&b).ok()).map(|i| {
                        let i = i.to_rgba8();
                        (i.width(), i.height(), i.into_raw())
                    });
                    (c, img)
                },
                |(c, img)| Msg::Imagem(c, img),
            )
        }))
    }

    fn pedir_miniaturas(&mut self) -> Task<Msg> {
        if self.config.visao_inicio != "grade" {
            return Task::none();
        }
        Task::batch(self.inicio.faltando().into_iter().map(|c| Task::perform(async move { (c.clone(), arquivos::miniatura(std::path::Path::new(&c))) }, |(c, s)| Msg::Pagina(MsgInicio::Miniatura(c, s)))))
    }

    // ---------------------------------------------------------------- MCP

    fn mcp(&mut self, p: PedidoMcp) -> Task<Msg> {
        let claro = self.claro;
        let sem_aba = self.ativa.is_none();
        let d = match self.ativa {
            Some(i) => &mut self.docs[i],
            None => &mut self.vazio,
        };
        // A IA pode gravar por cima do arquivo da aba (`cad_salvar`): a data nova não é "mudou no disco".
        let caminho = d.motor.ponte.caminho_do_arquivo().map(std::path::PathBuf::from);
        let data = |c: &Option<std::path::PathBuf>| c.as_ref().and_then(|c| std::fs::metadata(c).and_then(|m| m.modified()).ok());
        let antes = data(&caminho);
        let r = self.vivo.atender(&mut d.motor, &p, claro, &mut d.dxf_perderia);
        if let Some(incompleto) = r.incompleto {
            d.incompleto = incompleto;
            d.perdas_aceitas.clear();
        }
        let salvou = r.arquivo.is_none() && data(&caminho) != antes;
        if salvou {
            d.visto = data(&caminho);
        }
        if let Some(novo) = &r.arquivo {
            match novo.as_deref().and_then(|c| arquivos::formato_do_caminho(c).map(|f| (c, f))) {
                Some((c, f)) => {
                    let _ = d.motor.estado_de("documento_arquivo_definir", json!({ "caminho": c.to_string_lossy(), "formato": f.extensao(), "salvo": true }));
                    d.visto = std::fs::metadata(c).and_then(|m| m.modified()).ok();
                    arquivos::lembrar(c);
                }
                None => d.motor.ponte.esquecer_arquivo(),
            }
        }
        let mexeu = r.mudou_o_desenho || r.arquivo.is_some() || salvou;
        if mexeu {
            self.ia_em = Some(Instant::now());
            d.invalidar();
            // O desenho pode ser outro com o mesmo número de versão: a cópia de recuperação é refeita.
            if let Some(v) = self.copias.get_mut(&d.id) {
                *v = u64::MAX;
            }
            // A IA mexeu sem aba aberta: o desenho dela ganha uma aba (sem recarregar: o Ctrl+Z dela fica).
            if sem_aba {
                let novo = self.doc_novo();
                let mut d = std::mem::replace(&mut self.vazio, novo);
                d.ajustar();
                self.acrescentar(d);
            }
        }
        let abrir = r.abrir.into_iter().map(|a| Task::done(Msg::Abrir(Some(a.into()))));
        Task::batch(abrir.chain([if mexeu { self.carregar_imagens() } else { Task::none() }]))
    }

    // ---------------------------------------------------------------- teclado e menu

    /// O texto de atalho que o motor entende (`Ctrl+G`, `F8`, `Esc`), ou `None` para tecla solta comum.
    fn tecla_do_evento(key: &Key, m: Modifiers) -> Option<String> {
        let nome = match key {
            Key::Named(NamedKey::Escape) => "Esc".to_string(),
            Key::Named(NamedKey::Delete) => "Delete".to_string(),
            Key::Named(n) => {
                let s = format!("{n:?}");
                let tecla_f = s.starts_with('F') && s[1..].parse::<u8>().is_ok();
                if !tecla_f && !m.control_key() && !m.alt_key() {
                    return None;
                }
                s
            }
            Key::Character(c) if m.control_key() || m.alt_key() || m.super_key() => c.to_uppercase(),
            _ => return None,
        };
        let partes = [(m.control_key() || m.super_key()).then_some("Ctrl"), m.alt_key().then_some("Alt"), m.shift_key().then_some("Shift")];
        Some(partes.into_iter().flatten().chain([nome.as_str()]).collect::<Vec<_>>().join("+"))
    }

    /// As teclas da janela (não do motor): abas, painéis, Configurações, Monitor. `None` = não é delas.
    fn tecla_da_janela(&mut self, key: &Key, m: Modifiers) -> Option<Task<Msg>> {
        let c = |s: &str| matches!(key, Key::Character(x) if x.eq_ignore_ascii_case(s));
        let ctrl = m.control_key() || m.super_key();
        Some(match key {
            Key::Named(NamedKey::Escape) if self.caixa.is_some() || self.configuracoes.is_some() || self.camadas.is_some() || self.menu.is_some() || self.snap_modos_aberto || self.painel_faixa.is_some() => {
                self.caixa = None;
                self.configuracoes = None;
                self.camadas = None;
                self.menu = None;
                self.snap_modos_aberto = false;
                self.painel_faixa = None;
                self.pendente = None;
                Task::none()
            }
            Key::Named(NamedKey::F12) => self.janelas.alternar(Janela::Monitor, Size::new(980.0, 640.0), true),
            Key::Named(NamedKey::Tab) if ctrl && !self.docs.is_empty() => {
                let n = self.docs.len();
                let i = self.ativa.map_or(0, |a| if m.shift_key() { (a + n - 1) % n } else { (a + 1) % n });
                self.ativar(Some(i));
                Task::none()
            }
            _ if ctrl && c(",") => Task::done(Msg::Config(MsgConfig::Secao("aparencia"))),
            _ if ctrl && c("1") && self.ativa.is_some() => Task::done(Msg::Faixa(Pedido::Acao("propriedades"))),
            _ if ctrl && (c("w") || matches!(key, Key::Named(NamedKey::F4))) => {
                if let Some(i) = self.ativa {
                    self.pedir_fechar_aba(i);
                }
                Task::none()
            }
            _ if ctrl && m.shift_key() && c("f") => {
                self.config.fps = !self.config.fps;
                let _ = self.config.gravar();
                Task::none()
            }
            _ if ctrl && c("n") && self.ativa.is_none() => Task::done(Msg::PedirNovo),
            _ if ctrl && c("o") && self.ativa.is_none() => Task::done(Msg::Abrir(None)),
            _ => return None,
        })
    }

    fn tecla(&mut self, key: Key, m: Modifiers) -> Task<Msg> {
        // Com a opinião aberta, nenhuma tecla mexe no desenho de trás. A pergunta de salvar fica por cima dela.
        if self.opiniao.is_some() && self.caixa.is_none() {
            if matches!(key, Key::Named(NamedKey::Escape)) {
                self.opiniao = None;
            }
            return Task::none();
        }
        if let Some(t) = self.tecla_da_janela(&key, m) {
            return t;
        }
        // Com uma caixa aberta, as teclas são dela (1 a 5 na escolha da unidade).
        if let Some(Caixa::Unidade { .. }) = self.caixa {
            if let Key::Character(c) = &key {
                if let Some(u) = c.parse::<usize>().ok().and_then(|n| crate::caixas::UNIDADES.get(n.wrapping_sub(1))) {
                    return Task::done(Msg::Caixa(MsgCaixa::Unidade(u)));
                }
            }
        }
        if self.caixa.is_some() || self.configuracoes.is_some() || self.camadas.is_some() || self.ativa.is_none() {
            return Task::none();
        }
        let Some(d) = self.doc_mut() else { return Task::none() };
        if let Some(atalho) = Self::tecla_do_evento(&key, m) {
            let cancelar = matches!(key, Key::Named(NamedKey::Escape));
            if cancelar && d.moldura_largar() || atalho == "Delete" && d.estado.selecionados == 0 && d.moldura_apagar() {
                return Task::none();
            }
            let r: Result<crate::motor::RespostaAtalho, String> = d.motor.json("atalho", json!({ "tecla": atalho }));
            return match r {
                Ok(r) if r.tratado => {
                    d.aplicar(r.estado);
                    if cancelar {
                        self.comando.clear();
                    }
                    match r.janela.as_deref() {
                        Some("novo") => Task::done(Msg::PedirNovo),
                        Some("abrir") => Task::done(Msg::Abrir(None)),
                        Some("salvar") => Task::done(Msg::Salvar { como: false, formato: None }),
                        Some("salvar_como") => Task::done(Msg::Salvar { como: true, formato: None }),
                        _ => Task::none(),
                    }
                }
                Ok(_) => Task::none(),
                Err(e) => {
                    d.erro = Some(e);
                    Task::none()
                }
            };
        }
        match key {
            // Enter (e espaço, como no AutoCAD) com a caixa vazia repete/confirma.
            Key::Named(NamedKey::Enter | NamedKey::Space) => {
                d.pedir("digitar", json!({ "texto": "" }));
                Task::none()
            }
            // Tecla solta cai na linha de comando, como no AutoCAD.
            Key::Character(c) => {
                self.comando.push_str(&c);
                self.no_comando = true;
                Task::focus(ID_COMANDO)
            }
            _ => Task::none(),
        }
    }

    fn item_do_menu(&mut self, id: &str) -> Task<Msg> {
        self.menu = None;
        let fechar = crate::idioma::para_o_motor(&self.config.apelidos)["opcoes"]["fechar"][0].as_str().unwrap_or("").to_string();
        let Some(d) = self.doc_mut() else { return Task::none() };
        match id.split_once(':') {
            _ if id == "enter" => d.pedir("digitar", json!({ "texto": "" })),
            _ if id == "cancelar" => d.pedir("cancelar", serde_json::Value::Null),
            _ if id == "fechar" => d.pedir("digitar", json!({ "texto": fechar })),
            Some(("interruptor", nome)) => {
                let ligado = interruptor_ligado(d, nome);
                d.pedir("interruptor", json!({ "nome": nome, "ligado": !ligado }));
            }
            Some(("janela", "zoom_ajustar")) => d.ajustar(),
            Some(("janela", "propriedades")) => return Task::done(Msg::Faixa(Pedido::Acao("propriedades"))),
            Some(("janela", _)) => return Task::done(Msg::Config(MsgConfig::Secao("aparencia"))),
            _ => d.pedir("executar", json!({ "comando": id })),
        }
        Task::none()
    }

    fn faixa(&mut self, p: Pedido) -> Task<Msg> {
        self.painel_faixa = None;
        match p {
            Pedido::Painel(i) => self.painel_faixa = i,
            Pedido::Aba(i) => self.aba_faixa = i,
            Pedido::Comando(c) => {
                if let Some(d) = self.doc_mut() {
                    d.pedir("executar", json!({ "comando": c }));
                }
            }
            Pedido::Acao(a) => return self.acao(a),
        }
        Task::none()
    }

    /// As ações da interface (botões da faixa sem comando do motor).
    fn acao(&mut self, a: &str) -> Task<Msg> {
        let abrir_caixa = |app: &mut App, f: fn(&mut Doc) -> Result<Caixa, String>| {
            if let Some(d) = app.doc_mut() {
                match f(d) {
                    Ok(c) => app.caixa = Some(c),
                    Err(e) => app.avisar(tv("erro.folha", &[("motivo", &e)]), true),
                }
            }
        };
        match a {
            "camadas" => {
                self.camadas = match (self.camadas.take(), self.doc_mut()) {
                    (None, Some(d)) => Some(Camadas::abrir(d)),
                    _ => None,
                }
            }
            "propriedades" => {
                self.props = match (self.props.take(), self.doc_mut()) {
                    (None, Some(d)) => Some(Propriedades::abrir(d)),
                    _ => None,
                }
            }
            "hachura_padrao" => abrir_caixa(self, Caixa::hachura),
            "folha_inserir" => abrir_caixa(self, Caixa::folha_nova),
            "folha_escala" => abrir_caixa(self, Caixa::folha_escala),
            "folha_carimbo" => abrir_caixa(self, Caixa::carimbo),
            "exportar_pdf" => abrir_caixa(self, Caixa::exportar),
            "unidades" if self.ativa.is_some() => self.caixa = Some(Caixa::Unidade { trocar: true }),
            "vista_ajustar" => return Task::done(Msg::Ajustar),
            "zoom_mais" => return Task::done(Msg::Zoom(FATOR_DO_ZOOM)),
            "zoom_menos" => return Task::done(Msg::Zoom(1.0 / FATOR_DO_ZOOM)),
            "alternar_tema" => return Task::done(Msg::Tema),
            "salvar_dxf" => return self.salvar(true, Some(Formato::Dxf)),
            "salvar_dxf_r12" => return self.salvar(true, Some(Formato::DxfR12)),
            "salvar_fcdz" => return self.salvar(true, Some(Formato::Fcdz)),
            "monitor" => return self.janelas.alternar(Janela::Monitor, Size::new(980.0, 640.0), true),
            "configuracoes" => return Task::done(Msg::Config(MsgConfig::Secao("aparencia"))),
            "mcp" => return Task::done(Msg::Config(MsgConfig::Secao("mcp"))),
            "sobre" => return Task::done(Msg::Config(MsgConfig::Secao("sobre"))),
            "apelidos" => return Task::done(Msg::Config(MsgConfig::Secao("apelidos"))),
            _ => {}
        }
        Task::none()
    }

    // ---------------------------------------------------------------- preferências

    /// O `Config` mudou: grava e espalha pelo tema e por todos os desenhos abertos.
    fn config_mudou(&mut self, antes: &Config) {
        let _ = self.config.gravar();
        let c = self.config.clone();
        if c.tema != antes.tema || c.acento != antes.acento {
            self.claro = c.claro();
            definir_tema(!self.claro, c.acento);
        }
        let claro = self.claro;
        for d in self.docs.iter_mut().chain(std::iter::once(&mut self.vazio)) {
            if d.claro != claro {
                d.claro = claro;
                d.invalidar();
            }
            if c.fundo != antes.fundo {
                d.pedir("fundo_definir", json!({ "modo": c.fundo }));
            }
            if c.cota != antes.cota {
                d.pedir("cota_tamanho_definir", json!({ "tamanho": c.cota }));
            }
            if c.orto_angulo != antes.orto_angulo {
                d.pedir("orto_angulo_definir", json!({ "graus": c.orto_angulo }));
            }
            if c.apelidos != antes.apelidos {
                d.pedir("idioma_definir", crate::idioma::para_o_motor(&c.apelidos));
            }
        }
        if !self.angulos.contains(&format!("{}°", c.orto_angulo)) {
            self.angulos.push(format!("{}°", c.orto_angulo));
        }
    }

    fn configuracoes(&mut self, m: MsgConfig) -> Task<Msg> {
        let cfg = self.configuracoes.get_or_insert_with(|| Configuracoes::abrir("aparencia", &self.config));
        if let MsgConfig::Secao(s) = &m {
            cfg.secao = s;
        }
        let antes = self.config.clone();
        match cfg.update(m, &mut self.config) {
            configuracoes::Pedido::Fechar => self.configuracoes = None,
            configuracoes::Pedido::Mudou => self.config_mudou(&antes),
            configuracoes::Pedido::Interruptor(n, v) => {
                if let Some(d) = self.doc_mut() {
                    d.pedir("interruptor", json!({ "nome": n, "ligado": v }));
                }
            }
            configuracoes::Pedido::Salvar(como) => return self.salvar(como, None),
            configuracoes::Pedido::Copiar(s) => {
                self.avisar(t("config.mcp.copiado"), false);
                return Task::write_clipboard(s);
            }
            configuracoes::Pedido::Testar => return Task::perform(async { configuracoes::testar_mcp() }, |r| Msg::Config(MsgConfig::Testado(r))),
            configuracoes::Pedido::Monitor => return self.janelas.alternar(Janela::Monitor, Size::new(980.0, 640.0), true),
            configuracoes::Pedido::Opiniao => {
                self.configuracoes = None;
                self.opiniao = Some(nova_opiniao());
            }
            configuracoes::Pedido::Nada => {}
        }
        Task::none()
    }

    fn opiniao(&mut self, m: opiniao::Msg) -> Task<Msg> {
        let Some(o) = &mut self.opiniao else { return Task::none() };
        match o.atualizar(m) {
            opiniao::Acao::Nada => {}
            opiniao::Acao::Fechar => self.opiniao = None,
            opiniao::Acao::Copiar(texto) => {
                self.avisar(t("config.sobre.copiada"), false);
                return Task::write_clipboard(texto);
            }
            opiniao::Acao::Abrir(url) => {
                return Task::perform(
                    async move {
                        let u = url.clone();
                        let abriu = tokio::task::spawn_blocking(move || arquivos::abrir_endereco(&u)).await.unwrap_or(false);
                        (!abriu).then_some(url)
                    },
                    Msg::EnderecoAberto,
                );
            }
        }
        Task::none()
    }

    fn endereco_nao_abriu(&mut self, url: &str) {
        let texto = if url.starts_with("mailto:") { tv("config.sobre.semEmail", &[("contato", opiniao::CONTATO)]) } else { t("config.sobre.semNavegador") };
        self.avisar(texto, true);
    }

    fn caixa(&mut self, m: MsgCaixa) -> Task<Msg> {
        let Some(c) = self.caixa.as_mut() else { return Task::none() };
        let doc = match self.ativa {
            Some(i) => self.docs.get_mut(i),
            None => None,
        };
        match c.update(m, doc) {
            Saida::Nada => {}
            Saida::Fechar => {
                self.caixa = None;
                self.pendente = None;
            }
            Saida::Erro(e) => self.avisar(e, true),
            Saida::NovoDesenho(u) => {
                self.caixa = None;
                self.config.unidade = u.into();
                let _ = self.config.gravar();
                let mut d = self.doc_novo();
                d.pedir("documento_novo", json!({ "unidade": u }));
                let v = d.motor.vista("vista_inicial", json!({ "largura": d.vista.largura, "altura": d.vista.altura }));
                d.vista_mudou(v);
                self.acrescentar(d);
            }
            Saida::Confirmado(depois, salvar) => return self.confirmado(depois, salvar),
            Saida::Perdas(em_fcdz) => return self.perdas_respondidas(em_fcdz),
            Saida::ExportarPdf(bytes) => {
                self.caixa = None;
                let nome = self.doc().map_or_else(|| "desenho".into(), |d| std::path::Path::new(&d.nome()).file_stem().map_or_else(|| "desenho".into(), |s| s.to_string_lossy().into_owned()));
                self.pdf = Some(bytes);
                return Task::perform(
                    async move { rfd::AsyncFileDialog::new().set_file_name(format!("{nome}.pdf")).add_filter("PDF", &["pdf"]).save_file().await.map(|f| f.path().to_path_buf()) },
                    Msg::PdfDestino,
                );
            }
        }
        Task::none()
    }

    fn inicio_msg(&mut self, m: MsgInicio) -> Task<Msg> {
        match m {
            MsgInicio::Secao(projetos) => {
                self.inicio.secao_projetos = projetos;
                self.inicio.recarregar();
                return self.pedir_miniaturas();
            }
            MsgInicio::Sobre(c) => self.inicio.sobre = c,
            MsgInicio::Navegar(onde) => {
                self.inicio.onde = onde;
                self.inicio.recarregar();
                return self.pedir_miniaturas();
            }
            MsgInicio::Visao(v) => {
                self.config.visao_inicio = v.into();
                let _ = self.config.gravar();
                return self.pedir_miniaturas();
            }
            MsgInicio::Abrir(c) => return self.abrir(c),
            MsgInicio::TirarRecente(c) => {
                arquivos::alterar(|p| p.remover_recente(&c));
                self.inicio.recarregar();
            }
            MsgInicio::AdicionarProjeto => return Task::perform(arquivos::escolher_pasta(), |p| Msg::Pagina(MsgInicio::ProjetoEscolhido(p))),
            MsgInicio::ProjetoEscolhido(Some(p)) => {
                arquivos::alterar(|x| x.adicionar_projeto(&p.to_string_lossy()));
                self.inicio.onde = Some(p.to_string_lossy().into_owned());
                self.inicio.recarregar();
                return self.pedir_miniaturas();
            }
            MsgInicio::ProjetoEscolhido(None) => {}
            MsgInicio::TirarProjeto(p) => {
                arquivos::alterar(|x| x.remover_projeto(&p));
                if self.inicio.onde.as_deref() == Some(p.as_str()) {
                    self.inicio.onde = None;
                }
                self.inicio.recarregar();
            }
            MsgInicio::Miniatura(c, s) => {
                self.inicio.miniaturas.entry(c).or_default().1 = s.and_then(|s| pelicano::Svg::from_bytes(s.as_bytes()));
            }
        }
        Task::none()
    }

    fn tique(&mut self) -> Task<Msg> {
        self.avisos.retain(|(_, erro, quando)| quando.elapsed() < if *erro { ERRO_POR } else { AVISO_POR });
        self.vigiar_disco();
        if self.janelas.aberta(Janela::Monitor) {
            self.monitor.amostrar();
        }
        if !self.recuperados.is_empty() {
            recuperacao::abriu_bem();
        }
        self.copiar_para_recuperacao()
    }

    // ---------------------------------------------------------------- recuperação

    /// Copia os desenhos por salvar que mudaram desde a última cópia; a gravação corre em segundo plano.
    fn copiar_para_recuperacao(&mut self) -> Task<Msg> {
        if self.copiando || self.ultima_copia.is_some_and(|t| t.elapsed() < COPIAR_A_CADA) {
            return Task::none();
        }
        let copias = self.a_copiar();
        if copias.is_empty() {
            return Task::none();
        }
        self.copiando = true;
        self.ultima_copia = Some(Instant::now());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || recuperacao::gravar(copias)).await.unwrap_or_else(|e| recuperacao::Gravadas { certas: Vec::new(), erro: Some(e.to_string()) })
            },
            Msg::Copiado,
        )
    }

    pub(crate) fn a_copiar(&mut self) -> Vec<recuperacao::Copia> {
        let copias = &self.copias;
        self.docs
            .iter_mut()
            .filter(|d| d.estado.sujo && copias.get(&d.id) != Some(&d.estado.versao))
            .map(|d| recuperacao::Copia { id: d.id, versao: d.estado.versao, nome: d.nome(), doc: d.motor.ponte.documento_mut().copia_sem_historico() })
            .collect()
    }

    fn copiado(&mut self, r: recuperacao::Gravadas) {
        self.copiando = false;
        self.copias.extend(r.certas);
        match r.erro {
            // Uma vez por falha: de minuto em minuto o mesmo aviso só atrapalharia.
            Some(e) if !self.avisou_copia => {
                self.avisou_copia = true;
                self.avisar(tv("recuperacao.falhou", &[("motivo", &e)]), true);
            }
            Some(_) => {}
            None => self.avisou_copia = false,
        }
    }

    /// Apaga a cópia de quem foi salvo ou fechado (e a que terminou de gravar depois disso).
    fn limpar_copias(&mut self) {
        let docs = &self.docs;
        let por_salvar = |id: u64| docs.iter().any(|d| d.id == id && d.estado.sujo);
        self.copias.retain(|id, _| {
            let fica = por_salvar(*id);
            if !fica {
                recuperacao::apagar(*id);
            }
            fica
        });
        if !self.recuperados.is_empty() {
            let copias = &self.copias;
            self.recuperados.retain(|id| por_salvar(*id) && !copias.contains_key(id));
            if self.recuperados.is_empty() {
                recuperacao::apagar_recolhidas();
            }
        }
    }

    /// Os desenhos de uma execução que caiu voltam em abas, sem arquivo e por salvar.
    pub(crate) fn receber_recuperados(&mut self, desenhos: Vec<(String, PathBuf)>) {
        for (nome, copia) in desenhos {
            let mut d = self.doc_novo();
            if let Err(e) = std::fs::read(&copia).map_err(|e| e.to_string()).and_then(|b| d.motor.abrir(&b)) {
                let onde = recuperacao::guardar_estragada(&copia).unwrap_or(copia);
                self.avisar(tv("recuperacao.naoAbriu", &[("nome", &nome), ("motivo", &e), ("caminho", &onde.to_string_lossy())]), true);
                continue;
            }
            d.motor.ponte.documento_mut().marcar_por_salvar();
            let sem_extensao = nome.strip_suffix(".dxf").or_else(|| nome.strip_suffix(".fcdz")).unwrap_or(&nome);
            let marca = t("recuperacao.marca");
            d.sem_titulo = format!("{} {marca}", sem_extensao.trim_end_matches(marca.as_str()).trim_end());
            d.invalidar();
            d.ajustar();
            self.recuperados.push(d.id);
            self.acrescentar(d);
        }
        let voltaram = self.recuperados.len();
        if voltaram > 0 {
            self.avisar(tv("recuperacao.voltaram", &[("n", &voltaram.to_string())]), false);
        }
    }
}

impl App {
    /// A faixa mostra a camada atual e as propriedades da seleção: relidas quando o desenho ou a seleção mudam.
    fn recarregar_fita(&mut self) {
        let Some(i) = self.ativa else { return };
        let d = &mut self.docs[i];
        // Pelo id da aba, não pela posição: fechar uma aba põe outra no lugar com a mesma versão (todo arquivo abre na 1).
        let chave = (d.id, d.estado.versao ^ (d.estado.selecao_rev << 32));
        if self.versao_fita == Some(chave) {
            return;
        }
        self.versao_fita = Some(chave);
        self.fita.recarregar(d);
        if let Ok(tab) = d.motor.json::<crate::camadas::Tabela>("camadas", json!({})) {
            self.nomes_camadas = tab.linhas.iter().map(|l| l.nome.clone()).collect();
            self.camadas_fita = tab.linhas;
        }
    }

    fn camada_fita(&mut self, pedido: serde_json::Value) {
        let Some(d) = self.doc_mut() else { return };
        #[derive(serde::Deserialize)]
        struct R {
            erro: Option<String>,
            estado: crate::motor::Estado,
        }
        match d.motor.json::<R>("camada_acao", pedido) {
            Ok(r) => {
                d.aplicar(r.estado);
                if let Some(e) = r.erro {
                    self.avisar(t(&e), true);
                }
            }
            Err(e) => self.avisar(e, true),
        }
    }
}

fn nova_opiniao() -> Opiniao {
    Opiniao::nova("FeatherCAD", env!("CARGO_PKG_VERSION"), "feathercad")
}

pub fn interruptor_ligado(d: &Doc, nome: &str) -> bool {
    match nome {
        "snap" => d.estado.snap,
        "orto" => d.estado.orto,
        "osnap" => d.estado.osnap,
        _ => d.estado.fundo == "grade",
    }
}

impl pelicano::App for App {
    type Msg = Msg;

    fn theme(&self) -> Theme {
        tema()
    }

    fn update(&mut self, msg: Msg) -> Task<Msg> {
        let em_desenho = self.ativa.is_some();
        let tarefa = self.despachar(msg);
        // Fechar a última aba também volta à página inicial: as miniaturas do que foi salvo são refeitas.
        let miniaturas = if em_desenho && self.ativa.is_none() { self.pedir_miniaturas() } else { Task::none() };
        self.recolher_erros();
        if let (Some(p), Some(i)) = (self.props.as_mut(), self.ativa) {
            p.recarregar(&mut self.docs[i]);
        }
        self.limpar_copias();
        self.recarregar_fita();
        let imagens = self.carregar_imagens();
        Task::batch([tarefa, miniaturas, imagens])
    }

    fn subscription(&self) -> Subscription<Msg> {
        let mut s = vec![mcp_vivo::assinatura(Msg::Mcp), Subscription::every(Duration::from_secs(1)).map(|_| Msg::Tique)];
        if self.doc().is_some_and(|d| d.pan_pendente) {
            s.push(Subscription::every(crate::doc::QUADRO_DO_ARRASTO).map(|_| Msg::QuadroDoArrasto));
        }
        Subscription::batch(s)
    }

    fn on_event(&self, ev: &Event) -> Option<Msg> {
        match ev {
            Event::CloseRequested => Some(Msg::Fechar),
            Event::Maximized(m) => Some(Msg::Maximizada(*m)),
            Event::Resized(s) => Some(Msg::Tamanho(*s)),
            Event::ModifiersChanged(m) => Some(Msg::Mods(*m)),
            Event::Key { key: Key::Named(NamedKey::Escape), pressed: true, .. } if self.no_comando => Some(Msg::EscNoComando),
            Event::Key { key: Key::Named(NamedKey::Tab), pressed: true, .. } | Event::MousePressed(_) if self.no_comando => Some(Msg::SaiuDoComando),
            _ => None,
        }
    }

    fn on_window_event(&self, id: WindowId, ev: &Event) -> Option<Msg> {
        if id == WindowId::MAIN {
            return self.on_event(ev);
        }
        matches!(ev, Event::CloseRequested).then_some(Msg::FecharAuxiliar(id))
    }

    fn on_unhandled_event(&self, id: WindowId, ev: &Event) -> Option<Msg> {
        match ev {
            Event::Key { key: Key::Named(NamedKey::F12), pressed: true, .. } => Some(Msg::Tecla(Key::Named(NamedKey::F12), Modifiers::empty())),
            Event::Key { key, modifiers, pressed: true, .. } if id == WindowId::MAIN => Some(Msg::Tecla(key.clone(), *modifiers)),
            Event::FileDropped(c) if id == WindowId::MAIN => Some(Msg::Abrir(Some(c.clone()))),
            _ => None,
        }
    }

    fn view(&self) -> pelicano::Element<'_, Msg> {
        self.view_principal()
    }

    fn view_window(&self, id: WindowId) -> pelicano::Element<'_, Msg> {
        match self.janelas.tipo(id) {
            Some(Janela::Monitor) => self.view_monitor(id),
            None => self.view_principal(),
        }
    }
}

impl App {
    fn despachar(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Janela(cmd) => return Task::window(cmd),
            Msg::JanelaAux(id, cmd) => return Task::window_of(id, cmd),
            Msg::Puxar(d) => return Task::window(WindowCmd::DragResize(d)),
            Msg::Maximizada(m) => self.maximizada = m,
            Msg::Tamanho(s) => {
                self.tamanho_janela = s;
                self.painel_faixa = None;
            }
            Msg::Mods(m) => {
                self.mods = m;
                // Em todos: com Ctrl+Tab a tecla desce numa aba e sobe em outra.
                for d in &mut self.docs {
                    d.motor.ponte.segurar(m.shift_key(), m.control_key());
                }
                if let Some(d) = self.doc_mut() {
                    d.mover_cursor();
                }
            }
            Msg::Fechar => return self.continuar_saida(),
            Msg::FecharAuxiliar(id) => {
                self.janelas.retirar(id);
                return Task::window_of(id, WindowCmd::Close);
            }
            Msg::Area(ev) => {
                let Some(d) = self.doc_mut() else { return Task::none() };
                if let Some(m) = d.area(ev) {
                    self.menu = Some((m.canto, m.itens));
                }
            }
            Msg::Faixa(p) => return self.faixa(p),
            Msg::Enviar => {
                let texto = std::mem::take(&mut self.comando);
                if let Some(d) = self.doc_mut() {
                    d.pedir("digitar", json!({ "texto": texto }));
                }
            }
            Msg::Simples(c) => {
                if let Some(d) = self.doc_mut() {
                    d.pedir(c, serde_json::Value::Null);
                }
            }
            Msg::Interruptor(nome) => {
                if let Some(d) = self.doc_mut() {
                    let ligado = interruptor_ligado(d, nome);
                    d.pedir("interruptor", json!({ "nome": nome, "ligado": !ligado }));
                }
            }
            Msg::Fundo(modo) => {
                let antes = self.config.clone();
                self.config.fundo = modo.into();
                self.config_mudou(&antes);
            }
            Msg::OrtoAngulo(s) => {
                let antes = self.config.clone();
                self.config.orto_angulo = s.trim_end_matches('°').parse().unwrap_or(90.0);
                self.config_mudou(&antes);
            }
            Msg::SnapModo(tipo, v) => {
                self.config.snap_modos.insert(tipo.clone(), v);
                let _ = self.config.gravar();
                for d in self.docs.iter_mut().chain(std::iter::once(&mut self.vazio)) {
                    d.pedir("osnap_modos_definir", json!({ "modos": { tipo.clone(): v } }));
                }
            }
            Msg::AlternarSnapModos => self.snap_modos_aberto = !self.snap_modos_aberto,
            Msg::MenuItem(id) => return self.item_do_menu(&id),
            Msg::FecharMenu => {
                self.menu = None;
                self.snap_modos_aberto = false;
            }
            Msg::Digitando(_) | Msg::Tecla(..) | Msg::EscNoComando | Msg::SaiuDoComando => return self.teclado(msg),
            Msg::PedirNovo => self.caixa = Some(Caixa::Unidade { trocar: false }),
            Msg::Abrir(Some(c)) => return self.abrir(c),
            Msg::Abrir(None) => {
                let pasta = self.doc().and_then(|d| d.estado.arquivo.as_ref().map(|a| PathBuf::from(&a.caminho))).and_then(|c| c.parent().map(PathBuf::from)).or_else(arquivos::pasta_padrao);
                return Task::perform(arquivos::escolher_para_abrir(pasta), |c| match c {
                    Some(c) => Msg::Abrir(Some(c)),
                    None => Msg::FecharMenu,
                });
            }
            Msg::Salvar { como, formato } => return self.salvar(como, formato),
            Msg::Destino(id, Some((c, f))) => match self.indice_do(id) {
                Some(i) => return self.gravar_em(i, c, f),
                None => self.largar_pendente_de(id),
            },
            Msg::Destino(id, None) => self.destino_cancelado(id),
            Msg::PdfDestino(destino) => {
                if let (Some(mut c), Some(bytes)) = (destino, self.pdf.take()) {
                    if !c.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
                        c = arquivos::com_extensao(&c, "pdf");
                    }
                    match std::fs::write(&c, bytes) {
                        Ok(()) => self.avisar(tv("aviso.pdfGravado", &[("caminho", &c.display().to_string())]), false),
                        Err(e) => self.avisar(tv("erro.exportar", &[("motivo", &e.to_string())]), true),
                    }
                }
            }
            outra => return self.despachar_resto(outra),
        }
        Task::none()
    }
}

impl App {
    /// A segunda metade do `despachar` (abas, janelas, vista, faixa).
    /// O que se digita, e onde está o foco.
    // shortcut: clicar na linha de comando e dar Esc sem digitar nada ainda só tira o foco (o pelicano não avisa que o
    // campo ganhou foco); resolver quando o `text_input` tiver esse aviso.
    fn teclado(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Digitando(s) => {
                self.no_comando = true;
                // Espaço no fim do que se digitou vale como Enter (AutoCAD); depois do separador, a coordenada continua.
                let completo = s.strip_suffix(' ').is_some_and(|antes| antes == self.comando && !antes.ends_with([';', ',']));
                if completo && self.doc().is_some_and(|d| d.estado.espaco_confirma) {
                    return self.despachar(Msg::Enviar);
                }
                self.comando = s;
            }
            Msg::Tecla(k, m) => {
                if matches!(k, Key::Named(NamedKey::Escape)) {
                    self.no_comando = false;
                }
                return self.tecla(k, m);
            }
            // Se o campo não estava mesmo com o foco, o `Msg::Tecla` do mesmo Esc chegou antes e já fez o trabalho.
            Msg::EscNoComando if self.no_comando => {
                self.no_comando = false;
                return self.tecla(Key::Named(NamedKey::Escape), Modifiers::empty());
            }
            Msg::SaiuDoComando => self.no_comando = false,
            _ => {}
        }
        Task::none()
    }

    fn despachar_layout(&mut self, msg: &Msg) {
        match msg {
            Msg::ConfigurarLayout => {
                if let Some(d) = self.doc_mut() {
                    self.caixa = Caixa::layout(d);
                }
            }
            Msg::Viewport => {
                if let Some(d) = self.doc_mut() {
                    let primeira = d.estado.layouts.iter().find(|l| Some(&l.nome) == d.estado.aba.as_ref()).and_then(|l| l.viewports.first()).map(|v| v.id);
                    let id = if d.estado.viewport_aberta.is_some() { None } else { d.moldura_escolhida().or(primeira) };
                    d.pedir("papel_acao", json!({ "acao": "viewport_entrar", "id": id }));
                }
            }
            Msg::MolduraNova => {
                if let Some(d) = self.doc_mut() {
                    d.moldura_nova();
                }
            }
            Msg::MolduraApagar => {
                if let Some(d) = self.doc_mut() {
                    d.moldura_apagar();
                }
            }
            Msg::NovoLayout => {
                if let Some(d) = self.doc_mut() {
                    let nome = tv("rodape.layout", &[("n", &(d.estado.layouts.len() + 1).to_string())]);
                    d.pedir("papel_acao", json!({ "acao": "layout_novo", "nome": nome, "papel": "A4", "em_pe": false }));
                }
            }
            _ => {}
        }
    }

    fn despachar_resto(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Aba(i) => self.ativar(Some(i)),
            Msg::FecharAba(i) => self.pedir_fechar_aba(i),
            Msg::Inicio => self.ativar(None),
            Msg::Caixa(m) => return self.caixa(m),
            Msg::Camadas(m) => {
                let mods = self.mods;
                if let (Some(c), Some(i)) = (self.camadas.as_mut(), self.ativa) {
                    if c.update(m, &mut self.docs[i], mods) {
                        self.camadas = None;
                    }
                }
            }
            Msg::Props(m) => {
                if let (Some(p), Some(i)) = (self.props.as_mut(), self.ativa) {
                    if p.update(m, &mut self.docs[i]) {
                        self.props = None;
                    }
                }
            }
            Msg::Config(m) => return self.configuracoes(m),
            Msg::Opiniao(m) => return self.opiniao(m),
            Msg::EnderecoAberto(Some(url)) => self.endereco_nao_abriu(&url),
            Msg::Pagina(m) => return self.inicio_msg(m),
            Msg::Mcp(p) => return self.mcp(p),
            Msg::Monitor(e) => return self.monitor.atualizar(e),
            Msg::Tique => return self.tique(),
            Msg::Copiado(r) => self.copiado(r),
            Msg::QuadroDoArrasto => {
                if let Some(d) = self.doc_mut() {
                    d.em_dia();
                }
            }
            Msg::Imagem(c, img) => {
                let img = img.and_then(|(w, h, rgba)| Image::from_rgba(w, h, rgba));
                if img.is_none() {
                    self.monitor.registrar(Nivel::Aviso, "FeatherCAD", &format!("imagem não carregou: {c}"));
                }
                self.imagens.insert(c, img);
            }
            Msg::Tema => {
                let antes = self.config.clone();
                self.config.tema = if self.claro { "escuro".into() } else { "claro".into() };
                self.config_mudou(&antes);
            }
            Msg::Vista(rx, rz) => {
                if let Some(d) = self.doc_mut() {
                    d.girar_para(rx, rz);
                }
            }
            Msg::Zoom(f) => {
                if let Some(d) = self.doc_mut() {
                    d.zoom_no_centro(f);
                }
            }
            Msg::Ajustar => {
                if let Some(d) = self.doc_mut() {
                    d.ajustar();
                }
            }
            Msg::Espaco(nome) => {
                if let Some(d) = self.doc_mut() {
                    d.pedir("layout_alternar", json!({ "nome": nome }));
                }
            }
            Msg::Fita(m) => {
                if let Some(i) = self.ativa {
                    self.fita.update(m, &mut self.docs[i]);
                }
            }
            Msg::CamadaAtual(nome) => {
                if let Some(l) = self.camadas_fita.iter().find(|l| l.nome == nome) {
                    let i = l.indice;
                    self.camada_fita(json!({ "acao": "atual", "indices": [i] }));
                }
            }
            Msg::CamadaChave(prop) => {
                if let Some(l) = self.camadas_fita.iter().find(|l| l.atual) {
                    let valor = !match prop {
                        "ligada" => l.ligada,
                        "congelada" => l.congelada,
                        _ => l.bloqueada,
                    };
                    let i = l.indice;
                    self.camada_fita(json!({ "acao": "propriedade", "indices": [i], "propriedade": prop, "valor": valor }));
                }
            }
            Msg::ConfigurarLayout | Msg::Viewport | Msg::MolduraNova | Msg::MolduraApagar => self.despachar_layout(&msg),
            Msg::NovoLayout => {
                self.despachar_layout(&msg);
                return Task::snap_to(ID_LAYOUTS, Point::new(1.0, 0.0));
            }
            _ => {}
        }
        Task::none()
    }
}

/// Quantos objetos o aviso conta (um, se ele não diz).
fn quantos(m: &Mensagem) -> usize {
    m.vars.get("n").and_then(|n| n.parse().ok()).unwrap_or(1)
}

#[cfg(test)]
#[path = "testes_uso.rs"]
mod testes_uso;

#[cfg(test)]
mod testes {
    use super::*;

    fn manda(app: &mut App, m: Msg) {
        let _ = pelicano::App::update(app, m);
    }

    /// Um app com um desenho em mm que tem uma linha e uma hachura cheia com ilha (o R12 não tem hachura).
    fn app_com_hachura() -> App {
        arquivos::pasta_de_teste();
        let (mut app, _) = App::novo(Vec::new());
        manda(&mut app, Msg::PedirNovo);
        manda(&mut app, Msg::Caixa(MsgCaixa::Unidade("mm")));
        app.doc_mut().unwrap().pedir("linha_criar", json!({ "a": { "x": 0, "y": 0 }, "b": { "x": 9, "y": 0 } }));
        por_hachura(&mut app);
        app
    }

    fn por_hachura(app: &mut App) {
        use feathercad_core::documento::Geometria;
        use feathercad_core::geom::{Ponto, Vertice};
        let quadrado = |a: f64, b: f64| [(a, a), (b, a), (b, b), (a, b)].map(|(x, y)| Vertice { p: Ponto::novo(x, y), bulge: 0.0 }).to_vec();
        let d = app.doc_mut().unwrap();
        d.motor.ponte.documento_mut().adicionar_geometria(Geometria::Hachura { contornos: vec![quadrado(0.0, 9.0), quadrado(3.0, 6.0)], padrao: Vec::new(), nome: "SOLID".into() });
        let e = d.motor.estado().unwrap();
        d.aplicar(e);
    }

    fn perdas(app: &App) -> Option<Vec<&str>> {
        match &app.caixa {
            Some(Caixa::Perdas { lista, .. }) => Some(lista.iter().map(|m| m.chave.as_str()).collect()),
            _ => None,
        }
    }

    #[test]
    fn dxf_padrao_guarda_a_hachura_e_grava_sem_perguntar() {
        let mut app = app_com_hachura();
        let dxf = arquivos::pasta_de_teste().join("sem-perdas.dxf");
        let id = app.docs[0].id;
        manda(&mut app, Msg::Destino(id, Some((dxf.clone(), Formato::Dxf))));
        assert!(app.caixa.is_none() && !app.docs[0].incompleto && !app.docs[0].estado.sujo);
        assert_eq!(feathercad_io::abrir(&std::fs::read(&dxf).unwrap()).unwrap().doc.entidades().len(), 2);
    }

    #[test]
    fn dxf_que_perde_algo_pergunta_antes_de_gravar_e_cancelar_nao_fecha() {
        let mut app = app_com_hachura();
        let dxf = arquivos::pasta_de_teste().join("perdas.dxf");
        let _ = std::fs::remove_file(&dxf);
        let id = app.docs[0].id;
        manda(&mut app, Msg::FecharAba(0));
        manda(&mut app, Msg::Caixa(MsgCaixa::Salvar));
        manda(&mut app, Msg::Destino(id, Some((dxf.clone(), Formato::DxfR12))));
        assert!(perdas(&app).is_some_and(|l| l.len() == 1) && !dxf.exists(), "pergunta antes de tocar o disco");
        manda(&mut app, Msg::Caixa(MsgCaixa::Fechar));
        assert!(app.docs.len() == 1 && app.docs[0].estado.sujo && app.pendente.is_none(), "cancelar mantém a aba e o não salvo");
        assert!(app.a_copiar().iter().any(|c| c.id == id), "e a cópia de recuperação continua sendo feita");
        // Trocar de aba (ou abrir outro arquivo) com a pergunta aberta também larga o "salvar e fechar".
        app.pendente = Some(Depois::FecharAba(id));
        manda(&mut app, Msg::Destino(id, Some((dxf.clone(), Formato::DxfR12))));
        assert!(perdas(&app).is_some() && app.pendente.is_some());
        app.ativar(Some(0));
        assert!(app.caixa.is_none() && app.pendente.is_none());
        // Salvar em .fcdz grava tudo e fecha.
        manda(&mut app, Msg::FecharAba(0));
        manda(&mut app, Msg::Caixa(MsgCaixa::Salvar));
        manda(&mut app, Msg::Destino(id, Some((dxf.clone(), Formato::DxfR12))));
        manda(&mut app, Msg::Caixa(MsgCaixa::Salvar));
        assert!(app.docs.len() == 1 && !dxf.exists(), "o .fcdz ainda espera o nome");
        let fcdz = dxf.with_extension("fcdz");
        manda(&mut app, Msg::Destino(id, Some((fcdz.clone(), Formato::Fcdz))));
        assert!(app.docs.is_empty());
        assert_eq!(feathercad_io::abrir(&std::fs::read(&fcdz).unwrap()).unwrap().doc.entidades().len(), 2);
    }

    #[test]
    fn dxf_aceito_nao_repergunta_mas_diz_que_esta_incompleto() {
        let mut app = app_com_hachura();
        let dxf = arquivos::pasta_de_teste().join("aceito.dxf");
        let _ = std::fs::remove_file(&dxf);
        let id = app.docs[0].id;
        manda(&mut app, Msg::Destino(id, Some((dxf.clone(), Formato::DxfR12))));
        manda(&mut app, Msg::Caixa(MsgCaixa::Descartar));
        assert!(dxf.exists() && app.caixa.is_none() && !app.docs[0].estado.sujo);
        assert!(app.docs[0].incompleto && app.docs[0].titulo().contains(&t("perdas.marca")), "{}", app.docs[0].titulo());
        // Mais uma linha: nada novo se perde.
        let salvar = || Msg::Salvar { como: false, formato: None };
        app.doc_mut().unwrap().pedir("linha_criar", json!({ "a": { "x": 0, "y": 1 }, "b": { "x": 9, "y": 1 } }));
        manda(&mut app, salvar());
        assert!(app.caixa.is_none() && !app.docs[0].estado.sujo && app.docs[0].incompleto);
        // O arquivo mexido por fora não apaga da memória o que o DXF não tem.
        let depois = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().append(true).open(&dxf).unwrap().set_modified(depois).unwrap();
        app.vigiar_disco();
        assert_eq!(app.docs[0].motor.ponte.documento_mut().entidades().len(), 3);
        // Mais uma hachura: pergunta de novo.
        por_hachura(&mut app);
        manda(&mut app, salvar());
        assert!(perdas(&app).is_some());
        // Em .fcdz a marca some.
        manda(&mut app, Msg::Caixa(MsgCaixa::Salvar));
        manda(&mut app, Msg::Destino(id, Some((dxf.with_extension("fcdz"), Formato::Fcdz))));
        assert!(!app.docs[0].incompleto && app.docs[0].perdas_aceitas.is_empty());
    }

    #[test]
    fn ctrl_s_sobre_dxf_que_nao_abriu_inteiro_diz_o_motivo_e_protege_o_original() {
        let pasta = arquivos::pasta_de_teste();
        let original = pasta.join("de-fora.dxf");
        let dxf = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n0\n0\nXLINE\n8\n0\n10\n0\n20\n0\n0\nENDSEC\n0\nEOF\n";
        std::fs::write(&original, dxf).unwrap();
        let (mut app, _) = App::novo(Vec::new());
        manda(&mut app, Msg::Abrir(Some(original.clone())));
        let id = app.doc().unwrap().id;
        let salvar = || Msg::Salvar { como: false, formato: None };
        manda(&mut app, salvar());
        assert_eq!(perdas(&app).unwrap(), ["aviso.entidadesIgnoradas"]);
        // Aceito e o nome novo cancelado: o Ctrl+S seguinte pergunta outra vez, o original não é tocado.
        manda(&mut app, Msg::Caixa(MsgCaixa::Descartar));
        manda(&mut app, Msg::Destino(id, None));
        manda(&mut app, salvar());
        assert!(perdas(&app).is_some());
        manda(&mut app, Msg::Caixa(MsgCaixa::Fechar));
        // "Salvar como" por cima do original, sem ter visto a lista: pergunta também.
        manda(&mut app, Msg::Destino(id, Some((original.clone(), Formato::Dxf))));
        assert!(perdas(&app).is_some());
        assert_eq!(std::fs::read_to_string(&original).unwrap(), dxf);
        manda(&mut app, Msg::Caixa(MsgCaixa::Fechar));
        // Noutro arquivo nada mais se perde do que está na tela: grava direto e fica completo.
        manda(&mut app, Msg::Destino(id, Some((pasta.join("de-fora-R12.dxf"), Formato::Dxf))));
        let d = app.doc().unwrap();
        assert!(app.caixa.is_none() && !d.incompleto && !d.dxf_perderia);
        assert_eq!(std::fs::read_to_string(&original).unwrap(), dxf);
    }

    #[test]
    fn dxf_em_pes_pede_para_conferir_a_escala_e_o_ctrl_s_nao_acusa_perda() {
        let arq = arquivos::pasta_de_teste().join("pes.dxf");
        std::fs::write(&arq, "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n2\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n5\n21\n0\n0\nENDSEC\n0\nEOF\n").unwrap();
        let (mut app, _) = App::novo(Vec::new());
        manda(&mut app, Msg::Abrir(Some(arq)));
        assert_eq!(app.doc().unwrap().estado.unidade.as_deref(), Some("ft"));
        assert_eq!(app.avisos.last().map(|(s, ..)| s.clone()), Some(t("aviso.conferirPe")));
        manda(&mut app, Msg::Salvar { como: false, formato: None });
        assert!(app.caixa.is_none(), "a marca de unidade não é perda");
        manda(&mut app, Msg::PedirNovo);
        manda(&mut app, Msg::Caixa(MsgCaixa::Unidade("in")));
        assert_eq!(app.doc().unwrap().estado.unidade.as_deref(), Some("in"));
    }

    fn tecla(app: &mut App, k: Key) {
        let _ = pelicano::App::update(app, Msg::Tecla(k, Modifiers::empty()));
    }

    #[test]
    fn opiniao_sai_do_sobre_segura_as_teclas_e_esc_fecha() {
        arquivos::pasta_de_teste();
        let (mut app, _) = App::novo(Vec::new());
        assert!(app.opiniao.is_none(), "a pergunta não é da 1ª abertura");
        let _ = pelicano::App::update(&mut app, Msg::Caixa(MsgCaixa::Unidade("mm")));
        let _ = pelicano::App::update(&mut app, Msg::PedirNovo);
        let _ = pelicano::App::update(&mut app, Msg::Caixa(MsgCaixa::Unidade("mm")));
        assert!(app.ativa.is_some());
        let _ = pelicano::App::update(&mut app, Msg::Config(MsgConfig::Opiniao));
        assert!(app.opiniao.is_some() && app.configuracoes.is_none());
        tecla(&mut app, Key::Character("L".into()));
        assert!(app.comando.is_empty(), "a letra não cai na linha de comando de trás");
        let _ = pelicano::App::update(&mut app, Msg::EnderecoAberto(Some("mailto:x".into())));
        assert!(app.avisos.last().is_some_and(|(s, erro, _)| *erro && s.contains(opiniao::CONTATO)));
        tecla(&mut app, Key::Named(NamedKey::Escape));
        assert!(app.opiniao.is_none());
    }

    #[test]
    fn miniatura_e_refeita_quando_o_arquivo_muda_e_ao_fechar_a_ultima_aba() {
        let caminho = arquivos::pasta_de_teste().join("miniatura").join("m.fcdz");
        std::fs::create_dir_all(caminho.parent().unwrap()).unwrap();
        let (mut app, _) = App::novo(Vec::new());
        app.config.visao_inicio = "grade".into();
        app.inicio.secao_projetos = true;
        app.inicio.onde = caminho.parent().map(|p| p.to_string_lossy().into_owned());
        let c = caminho.to_string_lossy().into_owned();
        let mut d = app.doc_novo();
        d.pedir("documento_novo", json!({ "unidade": "mm" }));
        arquivos::gravar(&mut d.motor, &caminho, Formato::Fcdz).unwrap();
        app.inicio.recarregar();
        assert_eq!(app.inicio.faltando(), std::slice::from_ref(&c));
        assert!(app.inicio.faltando().is_empty(), "já pedida");
        // O arquivo mudou depois da miniatura, com um desenho aberto; fechar a aba volta à página inicial.
        app.acrescentar(d);
        let depois = std::time::SystemTime::now() + Duration::from_secs(5);
        std::fs::File::options().append(true).open(&caminho).unwrap().set_modified(depois).unwrap();
        let antes = app.inicio.miniaturas[&c].0;
        app.docs[0].estado.sujo = false;
        let _ = pelicano::App::update(&mut app, Msg::FecharAba(0));
        assert!(app.ativa.is_none());
        assert_ne!(app.inicio.miniaturas[&c].0, antes, "pedida de novo");
    }
}
