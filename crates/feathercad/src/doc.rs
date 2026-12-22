//! Um desenho aberto (uma aba): o motor dele (com o próprio Ctrl+Z), o último estado, a vista e a cena pintada, e os
//! gestos do mouse sobre a área (o antigo `area-desenho.ts`). Toda conta é do motor.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use feathercad_core::vista::Vista;
use pelicano::{MouseButton, Point, Size};
use serde_json::{json, Value};

use crate::area::{Cena, EventoArea};
use crate::motor::{Cursor, Estado, ItemDeMenu, Motor, Pega};
use crate::quadro;

pub const FATOR_DO_ZOOM: f32 = 1.25;
/// Dois cliques da roda em menos que isto enquadram o desenho (como no AutoCAD).
const DUPLO_CLIQUE: Duration = Duration::from_millis(350);
/// Um quadro de tela (60 Hz): um mouse de 1000 Hz não refaz o desenho inteiro mil vezes por segundo.
pub const QUADRO_DO_ARRASTO: Duration = Duration::from_millis(16);
/// Quanto o mouse precisa andar para o "grab" (ou a janela) valer como arrasto e não como clique.
const LIMIAR_DO_ARRASTO_PX: f32 = 4.0;

pub struct Doc {
    pub motor: Motor,
    pub estado: Estado,
    pub vista: Vista,
    pub cena: Cena,
    /// A vista, o fundo e o tema com que a cena foi feita: iguais = o motor pode responder "nada mudou".
    feito_com: Option<(Vista, String, bool)>,
    pub arrastados: Option<Arrastados>,
    /// O layout na tela, com o que as viewports dele mostram (vazio na aba Modelo).
    pub papel: crate::papel::Papel,
    pub cursor: Option<Cursor>,
    /// Os quadradinhos da seleção, na vista da cena.
    pub pegas: Vec<Pega>,
    pub mouse: Option<Point>,
    pub zoom: String,
    pan: Option<Point>,
    orbita: Option<Point>,
    /// O último clique com o botão esquerdo num layout (o duplo entra na viewport ou sai dela).
    ultimo_clique: Option<(Instant, Point)>,
    ultimo_clique_da_roda: Option<Instant>,
    /// Sem comando ativo, apertar sobre um objeto o "pega" (grab): arrastar move, soltar sem andar é um clique.
    pegou: Option<Point>,
    /// O botão desceu sobre uma pega: se andar até soltar, solta a pega ali; senão ela espera o 2º clique.
    puxando: Option<Point>,
    /// O botão desceu no vazio e abriu a janela de seleção: se andar até soltar, a janela fecha ali.
    janela_por_arrasto: Option<(Point, bool)>,
    /// Nome de "Sem título N" (o arquivo, quando houver, vem do estado).
    pub sem_titulo: String,
    pub claro: bool,
    pub erro: Option<String>,
    /// O que o motor demorou no último quadro (o medidor de FPS).
    pub ms_quadro: f32,
    /// A data do arquivo no disco quando foi lido ou gravado aqui: se mudar por fora, o desenho é recarregado.
    pub visto: Option<std::time::SystemTime>,
    /// Já avisou que o arquivo mudou no disco com alterações pendentes aqui (avisa uma vez por mudança de fora).
    pub avisou_conflito: bool,
    /// Identifica a aba enquanto uma caixa está aberta (o índice muda se outra aba fecha nesse meio-tempo).
    pub id: u64,
    /// Aberto de um DXF que perdeu algo na leitura: o Ctrl+S pergunta onde gravar em vez de regravar por cima
    /// (o que o app não lê sumiria do arquivo original).
    pub dxf_perderia: bool,
    /// O que a pessoa já aceitou perder ao gravar em DXF (chave do aviso → quantos): só pergunta de novo se aumentar.
    pub perdas_aceitas: BTreeMap<String, usize>,
    /// O DXF no disco tem menos do que o desenho aberto (a pessoa aceitou): o título diz, e o disco não o substitui.
    pub incompleto: bool,
    /// Arrastando a vista, o quadro sai no máximo a cada `QUADRO_DO_ARRASTO`; o que ficou para trás sai em `em_dia`.
    pub pan_pendente: bool,
    ultimo_quadro_do_pan: Option<Instant>,
}

/// Os objetos presos ao cursor, montados uma vez por arrasto: cada movimento do mouse só muda o `desvio`.
pub struct Arrastados {
    pub cena: Cena,
    /// Quanto o cursor andou (em pixels, já com snap e orto) desde que a cena foi montada.
    pub desvio: Point,
    /// O cursor de quando foi montada.
    origem: Point,
    /// Vista, versão do desenho, seleção e tema: se mudarem, monta de novo.
    feito_com: (Vista, u64, u64, bool),
}

/// O que o botão direito pediu: abrir o menu em `canto` (posição na janela).
pub struct PedidoDeMenu {
    pub canto: Point,
    pub itens: Vec<ItemDeMenu>,
}

impl Doc {
    /// Um motor novo com a língua e as preferências do usuário já entregues.
    pub fn novo(motor_inicial: Value, config: &crate::config::Config, sem_titulo: String, claro: bool) -> Doc {
        let mut motor = Motor::default();
        let _ = motor.estado_de("idioma_definir", motor_inicial);
        let _ = motor.estado_de("cota_tamanho_definir", json!({ "tamanho": config.cota }));
        let _ = motor.estado_de("orto_angulo_definir", json!({ "graus": config.orto_angulo }));
        if !config.snap_modos.is_empty() {
            let _ = motor.estado_de("osnap_modos_definir", json!({ "modos": config.snap_modos }));
        }
        let _ = motor.estado_de("fundo_definir", json!({ "modo": config.fundo }));
        let vista = motor.vista("vista_inicial", json!({ "largura": 800.0, "altura": 600.0 })).unwrap_or(Vista {
            centro: feathercad_core::geom::Ponto::novo(0.0, 0.0),
            escala: 1.0,
            largura: 800.0,
            altura: 600.0,
            rotacao_x: 0.0,
            rotacao_z: 0.0,
        });
        let estado = motor.estado().unwrap_or_default();
        Doc {
            motor,
            estado,
            vista,
            cena: Cena::default(),
            feito_com: None,
            arrastados: None,
            papel: Default::default(),
            cursor: None,
            pegas: Vec::new(),
            mouse: None,
            zoom: String::new(),
            pan: None,
            orbita: None,
            ultimo_clique: None,
            ultimo_clique_da_roda: None,
            pegou: None,
            puxando: None,
            janela_por_arrasto: None,
            sem_titulo,
            claro,
            erro: None,
            ms_quadro: 0.0,
            visto: None,
            avisou_conflito: false,
            dxf_perderia: false,
            perdas_aceitas: BTreeMap::new(),
            incompleto: false,
            pan_pendente: false,
            ultimo_quadro_do_pan: None,
            id: {
                static PROXIMO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
                PROXIMO.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
        }
    }

    pub fn nome(&self) -> String {
        self.estado.arquivo.as_ref().map_or_else(|| self.sem_titulo.clone(), |a| a.nome.clone())
    }

    /// O nome para a aba e a janela, com o que o disco ainda não tem: `•` por salvar e "(DXF incompleto)".
    pub fn titulo(&self) -> String {
        let marca = if self.incompleto { format!(" {}", crate::idioma::t("perdas.marca")) } else { String::new() };
        format!("{}{marca}{}", self.nome(), if self.estado.sujo { " •" } else { "" })
    }

    // ---------------------------------------------------------------- estado e quadro

    pub fn aplicar(&mut self, e: Estado) {
        let aba = std::mem::replace(&mut self.estado, e).aba;
        if aba != self.estado.aba {
            return self.aba_mudou(aba);
        }
        self.redesenhar();
        self.mover_cursor();
    }

    /// Um pedido que devolve o estado: aplica ou guarda o erro (texto ou chave da língua) para a interface mostrar.
    pub fn pedir(&mut self, comando: &str, corpo: Value) {
        match self.motor.estado_de(comando, corpo) {
            Ok(e) => self.aplicar(e),
            Err(e) => self.erro = Some(crate::idioma::t(&e)),
        }
    }

    /// O desenho mudou por fora (MCP, arquivo recarregado, tema): a cena guardada não vale mais.
    pub fn invalidar(&mut self) {
        self.feito_com = None;
        if let Ok(e) = self.motor.estado() {
            self.aplicar(e);
        }
    }

    /// Pede o quadro ao motor; se nada mudou (mesma versão, vista, fundo e tema), ele responde `FCQ0` e a cena fica.
    pub fn redesenhar(&mut self) {
        let inicio = Instant::now();
        let chave = (self.vista, self.estado.fundo.clone(), self.claro);
        let conhecida = if self.feito_com.as_ref() == Some(&chave) { self.cena.versao } else { None };
        match self.motor.quadro(&self.vista, conhecida, self.claro).and_then(|b| quadro::ler(&b)) {
            Ok(Some(q)) => {
                self.cena = Cena::nova(q, &self.estado.fundo, self.tamanho(), &self.vista);
                self.feito_com = Some(chave);
            }
            Ok(None) => {}
            Err(e) => self.erro = Some(e),
        }
        self.pegas = if self.estado.selecionados > 0 { self.motor.pegas(&self.vista) } else { Vec::new() };
        self.redesenhar_papel();
        self.ms_quadro = inicio.elapsed().as_secs_f32() * 1000.0;
    }

    /// Desenha o quadro que o arrasto da vista deixou para trás.
    pub fn em_dia(&mut self) {
        if self.pan_pendente {
            self.pan_pendente = false;
            self.redesenhar();
        }
    }

    pub fn tamanho(&self) -> Size {
        Size::new(self.vista.largura as f32, self.vista.altura as f32)
    }

    pub fn mover_cursor(&mut self) {
        let Some(m) = self.mouse else { return };
        self.cursor = self.motor.cursor(&self.vista, m.x, m.y);
        let origem = match (&self.cursor, self.pegou) {
            (Some(c), Some(_)) => Point::new(c.x, c.y),
            _ => {
                self.arrastados = None;
                return;
            }
        };
        let feito_com = (self.vista, self.estado.versao, self.estado.selecao_rev, self.claro);
        // Com a vista girada, um snap em outra altura anda na tela o que os objetos não andam: monta sempre.
        let de_cima = self.vista.rotacao_x == 0.0 && self.vista.rotacao_z == 0.0;
        if let Some(a) = self.arrastados.as_mut().filter(|a| de_cima && a.feito_com == feito_com) {
            a.desvio = Point::new(origem.x - a.origem.x, origem.y - a.origem.y);
            return;
        }
        let q = self.motor.quadro_arrasto(&self.vista, m.x, m.y, self.claro).and_then(|b| quadro::ler(&b));
        self.arrastados = q.ok().flatten().map(|q| {
            let cena = Cena::nova(q, "nada", self.tamanho(), &self.vista);
            Arrastados { cena, desvio: Point::new(0.0, 0.0), origem, feito_com }
        });
    }

    pub fn vista_mudou(&mut self, v: Result<Vista, String>) {
        match v {
            Ok(v) => self.vista = v,
            Err(e) => self.erro = Some(e),
        }
        self.zoom = self.motor.vista_texto(&self.vista);
        self.redesenhar();
        self.mover_cursor();
    }

    /// Anda ou aproxima o Modelo dentro da viewport em que se entrou. `false` = quem anda é a vista.
    fn navegar_na_viewport(&mut self, corpo: Value) -> bool {
        if self.estado.viewport_aberta.is_none() {
            return false;
        }
        match self.motor.json::<Option<Estado>>("viewport_navegar", corpo) {
            Ok(Some(e)) => {
                self.estado = e;
                true
            }
            Ok(None) => false,
            Err(e) => {
                self.erro = Some(e);
                false
            }
        }
    }

    pub fn zoom_em(&mut self, x: f32, y: f32, fator: f32) {
        if self.navegar_na_viewport(json!({ "vista": self.vista, "x": x, "y": y, "fator": fator })) {
            self.redesenhar();
            self.mover_cursor();
            return;
        }
        let v = self.motor.vista("vista_zoom", json!({ "vista": self.vista, "x": x, "y": y, "fator": fator }));
        self.vista_mudou(v);
    }

    pub fn zoom_no_centro(&mut self, fator: f32) {
        self.zoom_em(self.vista.largura as f32 / 2.0, self.vista.altura as f32 / 2.0, fator);
    }

    pub fn ajustar(&mut self) {
        let v = self.motor.vista("vista_ajustar", json!({ "vista": self.vista }));
        self.vista_mudou(v);
    }

    /// Gira a vista 3D (graus); `(0, 0)` = vista de cima.
    pub fn girar_para(&mut self, rx: f64, rz: f64) {
        if self.estado.aba.is_some() {
            return; // o papel não gira
        }
        self.vista.rotacao_x = rx.clamp(-180.0, 180.0);
        self.vista.rotacao_z = rz.rem_euclid(360.0);
        self.vista_mudou(Ok(self.vista));
    }

    // ---------------------------------------------------------------- mouse

    /// Um evento da área. Devolve o menu do botão direito, quando é o caso.
    pub fn area(&mut self, ev: EventoArea) -> Option<PedidoDeMenu> {
        match ev {
            EventoArea::Tamanho(s) => {
                self.vista.largura = f64::from(s.width.max(1.0));
                self.vista.altura = f64::from(s.height.max(1.0));
                self.vista_mudou(Ok(self.vista));
            }
            EventoArea::Mover(p) => {
                if let Some(antes) = self.orbita {
                    self.orbita = Some(p);
                    self.girar_para(self.vista.rotacao_x + f64::from(p.y - antes.y) * 0.5, self.vista.rotacao_z + f64::from(p.x - antes.x) * 0.5);
                } else if let Some(antes) = self.pan {
                    self.pan = Some(p);
                    let (dx, dy) = (p.x - antes.x, p.y - antes.y);
                    if !self.navegar_na_viewport(json!({ "vista": self.vista, "x": p.x, "y": p.y, "dx": dx, "dy": dy })) {
                        let v = self.motor.vista("vista_deslocar", json!({ "vista": self.vista, "dx": dx, "dy": dy }));
                        self.vista = v.unwrap_or(self.vista);
                    }
                    if self.ultimo_quadro_do_pan.is_none_or(|t| t.elapsed() >= QUADRO_DO_ARRASTO) {
                        self.ultimo_quadro_do_pan = Some(Instant::now());
                        self.pan_pendente = false;
                        self.redesenhar();
                    } else {
                        self.pan_pendente = true;
                    }
                }
                self.mouse = Some(p);
                if self.moldura_levar(p) {
                    self.cursor = None;
                    return None;
                }
                // Arrastando a vista o snap não serve: não consulta o motor a cada evento.
                if self.pan.is_none() {
                    self.mover_cursor();
                }
            }
            EventoArea::Saiu => {
                self.mouse = None;
                self.cursor = None;
            }
            EventoArea::Roda(dy, p) => {
                // Positivo = roda para cima = aproximar; um "clique" de roda (~100 px) dá 1,25×.
                let fator = FATOR_DO_ZOOM.powf(dy.clamp(-120.0, 120.0) / 100.0);
                self.mouse = Some(p);
                self.zoom_em(p.x, p.y, fator);
            }
            EventoArea::Apertar(b, p, global, shift) => return self.apertar(b, p, global, shift),
            EventoArea::Soltar(b, p) => self.soltar(b, p),
        }
        None
    }

    fn apertar(&mut self, botao: MouseButton, p: Point, global: Point, shift: bool) -> Option<PedidoDeMenu> {
        self.mouse = Some(p);
        match botao {
            // Shift + roda apertada = órbita 3D (como no AutoCAD).
            MouseButton::Middle if shift => self.orbita = Some(p),
            MouseButton::Middle => {
                if self.ultimo_clique_da_roda.is_some_and(|t| t.elapsed() < DUPLO_CLIQUE) {
                    self.ajustar();
                }
                self.ultimo_clique_da_roda = Some(Instant::now());
                self.pan = Some(p);
            }
            MouseButton::Left => {
                if self.estado.aba.is_some() && self.estado.ferramenta == "nenhuma" {
                    let duplo = self.ultimo_clique.take().is_some_and(|(t, a)| t.elapsed() < DUPLO_CLIQUE && (p.x - a.x).hypot(p.y - a.y) < LIMIAR_DO_ARRASTO_PX);
                    if duplo {
                        match self.motor.json::<Option<Estado>>("viewport_duplo_clique", json!({ "vista": self.vista, "x": p.x, "y": p.y })) {
                            Ok(Some(e)) => {
                                (self.janela_por_arrasto, self.pegou, self.puxando) = (None, None, None);
                                self.aplicar(e);
                                return None;
                            }
                            Ok(None) => {}
                            Err(e) => self.erro = Some(e),
                        }
                    } else {
                        self.ultimo_clique = Some((Instant::now(), p));
                    }
                    if !self.estado.janela_pendente && self.moldura_pegar(p) {
                        self.ultimo_clique = None;
                        return None;
                    }
                }
                if !shift && self.estado.ferramenta == "nenhuma" {
                    if let Ok(e) = self.motor.mouse("arrasto_iniciar", &self.vista, p.x, p.y, false) {
                        if e.ferramenta == "pega" {
                            self.puxando = Some(p);
                            self.aplicar(e);
                            return None;
                        }
                        if e.arrastando {
                            self.pegou = Some(p);
                            self.aplicar(e);
                            return None;
                        }
                    }
                }
                let antes = self.estado.janela_pendente;
                match self.motor.mouse("clique", &self.vista, p.x, p.y, shift) {
                    Ok(e) => self.aplicar(e),
                    Err(e) => self.erro = Some(e),
                }
                // Abriu a janela agora (não era o 2º clique de uma já aberta): arrastar até soltar a fecha.
                self.janela_por_arrasto = (!antes && self.estado.janela_pendente).then_some((p, shift));
            }
            MouseButton::Right => match self.motor.menu(&self.vista, p.x, p.y) {
                Ok((e, itens)) => {
                    self.aplicar(e);
                    return Some(PedidoDeMenu { canto: global, itens });
                }
                Err(e) => self.erro = Some(e),
            },
            _ => {}
        }
        None
    }

    fn soltar(&mut self, botao: MouseButton, p: Point) {
        if botao == MouseButton::Middle {
            self.pan = None;
            self.orbita = None;
            self.em_dia();
            self.mover_cursor();
            return;
        }
        if botao != MouseButton::Left {
            return;
        }
        if self.moldura_soltar(LIMIAR_DO_ARRASTO_PX) {
            self.mover_cursor();
            return;
        }
        let andou = |a: Point| (p.x - a.x).hypot(p.y - a.y) >= LIMIAR_DO_ARRASTO_PX;
        if let Some((inicio, aditivo)) = self.janela_por_arrasto.take() {
            // Andou: soltar fecha a janela. Não andou: segue esperando o 2º clique.
            if andou(inicio) {
                let r = self.motor.mouse("clique", &self.vista, p.x, p.y, aditivo);
                self.resultado(r);
            }
        }
        // O Esc no meio larga a pega: aí o soltar não é clique nenhum.
        if self.puxando.take().is_some_and(andou) && self.estado.ferramenta == "pega" {
            let r = self.motor.mouse("clique", &self.vista, p.x, p.y, false);
            self.resultado(r);
        }
        if let Some(inicio) = self.pegou.take() {
            let r = if andou(inicio) {
                self.motor.mouse("arrasto_fim", &self.vista, p.x, p.y, false)
            } else {
                let _ = self.motor.estado_de("arrasto_cancelar", Value::Null);
                self.motor.mouse("clique", &self.vista, inicio.x, inicio.y, false)
            };
            self.arrastados = None;
            self.resultado(r);
        }
    }

    fn resultado(&mut self, r: Result<Estado, String>) {
        match r {
            Ok(e) => self.aplicar(e),
            Err(e) => self.erro = Some(e),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Um desenho aberto do DXF, com tudo selecionado e preso ao cursor em `p`.
    fn arrastando(entidades: &str, p: Point) -> Doc {
        let mut d = Doc::novo(json!({}), &crate::config::Config::default(), String::new(), false);
        let dxf = format!("0\nSECTION\n2\nENTITIES\n{entidades}0\nENDSEC\n0\nEOF\n");
        d.motor.ponte.chamar("documento_abrir", dxf.as_bytes()).unwrap();
        d.invalidar();
        for canto in [-20_000.0, 20_000.0] {
            let e = d.motor.mouse("clique", &d.vista, canto, canto, false).unwrap();
            d.aplicar(e);
        }
        d.mouse = Some(p);
        d.apertar(MouseButton::Left, p, p, false);
        d
    }

    #[test]
    fn arrastar_so_translada_a_cena_montada_no_comeco() {
        // A tela mostra x de -400 a 400: o texto e a hachura começam fora dela.
        let ent = "0\nLINE\n8\n0\n10\n0\n20\n0\n11\n100\n21\n50\n0\nTEXT\n8\n0\n10\n900\n20\n0\n40\n20\n1\nlonge\n\
0\nHATCH\n8\n0\n2\nSOLID\n70\n1\n91\n1\n92\n2\n72\n0\n73\n1\n93\n3\n10\n900\n20\n0\n10\n950\n20\n0\n10\n950\n20\n50\n";
        let inicio = Point::new(425.0, 287.5); // na linha, longe das pegas
        let mut d = arrastando(ent, inicio);
        assert!(d.pegou.is_some());
        let ler = |d: &mut Doc, p: Point| quadro::ler(&d.motor.quadro_arrasto(&d.vista, p.x, p.y, false).unwrap()).unwrap().unwrap();
        d.area(EventoArea::Mover(inicio));
        let (q0, origem) = (ler(&mut d, inicio), d.arrastados.as_ref().unwrap().origem);
        assert_eq!((q0.segmentos.len(), q0.textos.len(), q0.preenchimentos.len()), (1, 1, 1), "o que está fora da tela vai junto");
        let fim = Point::new(133.0, 390.0);
        d.area(EventoArea::Mover(fim));
        let q = ler(&mut d, fim);
        let a = d.arrastados.as_ref().unwrap();
        assert_eq!(a.origem, origem, "a mesma cena");
        let perto = |antes: f32, agora: f32, desvio: f32| assert!((antes + desvio - agora).abs() < 0.01, "{antes} + {desvio} != {agora}");
        perto(q0.segmentos[0].0[0], q.segmentos[0].0[0], a.desvio.x);
        perto(q0.segmentos[0].0[1], q.segmentos[0].0[1], a.desvio.y);
        perto(q0.textos[0].x, q.textos[0].x, a.desvio.x);
        perto(q0.preenchimentos[0].lacos[0][0].1, q.preenchimentos[0].lacos[0][0].1, a.desvio.y);
        // Mudou o zoom no meio do arrasto: a cena é outra.
        d.zoom_em(fim.x, fim.y, 2.0);
        assert_eq!(d.arrastados.as_ref().unwrap().desvio, Point::new(0.0, 0.0));
        d.soltar(MouseButton::Left, fim);
        assert!(d.arrastados.is_none());
    }
}
