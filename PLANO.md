# FanSentry: planejamento

Monitor leve de temperatura e ventoinhas para o Dell G15 5515, de código aberto. Depois, troca de perfil térmico com proteção contra ventoinha travada.

> FanSentry: lightweight fan and temperature monitor for Dell G15 laptops. Unofficial alternative to Alienware Command Center.

Pesquisa do nome em 24/12/2026: nenhum programa chamado FanSentry na busca da web nem no GitHub. Falta consultar o INPI (existe uma empresa de software chamada Sentry).

**Situação (24/12/2026):** Etapa 1 concluída: a leitura real bate com o AWCC. A bandeja (Etapa 2) e a janela (Etapa 3) estão prontas e testadas no simulador; instaladas e testadas no notebook em 24/12/2026; falta usar por um dia. Proteções em `docs/SEGURANCA.md`. Protótipo das telas em `docs/prototipo/index.html`.

## 1. Objetivo

- Mostrar temperatura e rotação gastando pouca memória e CPU.
- Avisar se as ventoinhas travarem.
- Oferecer as principais funções do Alienware Command Center (seção 11), uma de cada vez e com proteção.

**Fora do projeto:** overclock, driver próprio, acesso direto ao chip das ventoinhas (EC), telemetria e acesso à rede.

Nenhum programa pode garantir zero bugs. A meta é que uma falha do FanSentry não piore a refrigeração.

## 2. O que já sabemos do notebook

Medido em novembro de 2026, com BIOS 1.32.0:

| Item | Valor |
|---|---|
| Interface | WMI `root\WMI`, classe `AWCCWmiMethodFunction` (exige administrador) |
| Ventoinhas | `0x32` (CPU) e `0x33` (GPU) |
| Sensores | `0x01` (CPU) e `0x06` (GPU) |
| Perfis | Só `0x97` (Balanced). O G-Mode é `0xAB` e não aparece na lista |
| Perfil Custom | `0x00`, usado pelo AWCC |
| G-Mode | 5.000 / 4.700 RPM em 10 s |
| Balanced sob carga | 3.100 a 3.400 RPM, sobe devagar |
| Custom do AWCC sob carga | 4.100 / 3.700 RPM em 10 s |
| **Travado** | 2.800 / 2.500 RPM fixos, com a CPU a 91 °C |

Reiniciar não destravou. Funcionou desligar, tirar o carregador e segurar o botão de ligar por 30 s. Outros donos destravaram ligando e desligando o G-Mode, mas isso ainda não foi testado neste notebook.

## 3. Stack

| Parte | Escolha | Motivo |
|---|---|---|
| Linguagem | Rust estável, alvo MSVC | Leve, sem runtime |
| WMI | crate `windows` (Microsoft) | Acesso direto, sem abrir PowerShell |
| Janela | Slint 1.x | Telas e animações nativas, sem navegador embutido. Desenho por software, sem placa de vídeo. Usar pela licença gratuita (exige citar o Slint no "Sobre") ou GPLv3; o nosso código continua MIT |
| Bandeja | crate `windows`, direto | Não precisou de outra dependência |
| Configuração | `serde` + `toml` | Arquivo simples de editar |
| Histórico | CSV com tamanho limitado | Abre no Excel, sem banco de dados |
| Testes | `cargo test` + hardware simulado | Testa falhas sem mexer no notebook |
| CI | GitHub Actions no Windows | Testa e compila a cada mudança |

Electron e Tauri ficaram de fora porque carregam um navegador. A janela fecha de verdade ao ser minimizada para a bandeja, para liberar memória.

## 4. Estrutura

```
fansentry/
  crates/
    fansentry-core/   regras puras: leituras, validação, detector de travamento
    fansentry-wmi/    única parte que fala com o hardware
    fansentry-sim/    notebook simulado para testes
    fansentry-cli/    comando de terminal
    fansentry-tray/   ícone na bandeja
    fansentry-ui/     janela em Slint, aberta pela bandeja em outro processo
  docs/            protocolo e modelos testados
```

O núcleo depende de uma interface (`trait`) de leitura, não do WMI. Assim, os mesmos testes rodam no simulador.

## 5. Regras de segurança

1. **Só leitura na versão 0.1.** O código terá uma lista fechada de pares método + operação permitidos:
   - `Thermal_Information`: `0x02`, `0x03`, `0x04`, `0x05`, `0x09`, `0x0B`, `0x0C`
   - `GameShiftStatus`: somente `0x02`. **A operação `0x01` do mesmo método liga e desliga o G-Mode**, então liberar pelo nome do método não basta.
   - `Thermal_Control`: não existe na versão 0.1.
2. **Validar toda leitura.** `0xFFFFFFFF` é erro. Valores impossíveis aparecem como "sem leitura", nunca como número.
3. **Perfis vêm do firmware.** Nunca supor que `0xA0` existe.
4. **Erros aparecem para o usuário.** Nada de ignorar falha em silêncio.
5. **Tempo limite** nas chamadas WMI, fora da thread da interface.
6. **Modelo desconhecido:** somente leitura, sempre.

## 6. Detector de travamento

Valores iniciais, a calibrar com o histórico real:

- **Suspeita:** CPU a 85 °C ou mais **e** ventoinha da CPU abaixo de 3.000 RPM por 20 s. Depois da suspeita, só esfriar abaixo de 80 °C ou a rotação subir desfaz a contagem.
- **Reforço:** a temperatura sobe e a rotação não muda.
- **Não é travamento:** ventoinha parada com o notebook frio.
- **Sem leitura** por várias tentativas também gera aviso.

Na versão 0.1 ele **só avisa e registra**. Não corrige nada.

## 7. Etapas

### Etapa 0: preparação
- [x] Instalar Rust (rustup), as ferramentas C++ da Microsoft (MSVC) e o Windows SDK, de fontes oficiais
- [x] Criar repositório Git
- [x] Criar projeto vazio que compila
- [x] Definir funções e protótipo das telas

### Etapa 1: leitura no terminal (0.1)
- [x] Núcleo, simulador e testes primeiro
- [x] `fansentry status` e `fansentry registrar`, no simulador e no notebook
- [x] Comparar com o AWCC, parado e sob carga (só do processador; falta conferir com um jogo)

Medido em 24/12/2026, no perfil Custom do AWCC:

| Situação | FanSentry | AWCC |
|---|---|---|
| Uso leve | CPU 70 °C, GPU 55 °C, 3.800 / 3.300 RPM | 70 °C, 55 °C, 90% / 84% |
| Processador sob carga | CPU 91 °C, GPU 59 °C, 3.800 / 3.200 RPM | 91 °C, 59 °C, 90% / 82% |

O firmware informa máximos de 4.200 / 3.900 RPM, e é sobre eles que o AWCC calcula a porcentagem. O G-Mode passa disso (5.000 / 4.700).

**Pronto quando:** as leituras batem com o AWCC e um teste prova que operações fora da lista são recusadas.

### Etapa 2: bandeja (0.2)
- [x] Temperatura e RPM na bandeja, avisos e histórico, no simulador e no notebook (o aviso de travamento só no simulador)
- [ ] Tratar suspensão, retorno e bloqueio de tela (testado com mensagens simuladas; falta suspender de verdade)
- [x] Semana simulada: 302.400 leituras, 56 travamentos avisados em até 30 s, nenhum alarme falso (`crates/fansentry-sim/tests/semana.rs`)
- [ ] Usar por um dia junto com o AWCC, com jogo e uma suspensão (o usuário trocou a semana por um dia em 24/12/2026)

**Pronto quando:** roda o dia sem travar. Metas: menos de 20 MB de RAM e CPU perto de 0%.

### Etapa 3: janela (0.3)
- [x] Refazer a tela Início do protótipo em Slint, ainda só com leitura (testada no simulador e no notebook)
- [x] Animações pausadas com a janela minimizada (0 ms de processador em 5 s)
- [ ] Respeitar a opção do Windows de reduzir animações (feito, falta conferir)

### Etapa 4: modos (0.4), só depois da sua aprovação
- [ ] Balanced e G-Mode, conferindo o resultado depois de cada troca
- [ ] Nenhum comando enquanto o AWCC estiver aberto
- [ ] Vigia em processo separado, que liga o G-Mode se houver travamento ou se o principal cair
- [ ] Voltar a um perfil de fábrica antes de encerrar o AWCC
- [ ] Testar no simulador e depois no notebook, com você presente

**Limite conhecido:** se a própria interface da Dell parar de responder, o vigia também não consegue agir. Nesse caso, ele avisa para desligar.

### Etapa 5: curva personalizada (0.5), a parte mais arriscada
- [ ] Nova aprovação sua, depois de a Etapa 4 rodar bem por pelo menos duas semanas
- [ ] Mínimo de rotação que a curva não ultrapassa para baixo, calibrado no notebook
- [ ] Voltar ao Balanced ao fechar, suspender, bloquear a tela ou dar erro

### Etapa 6: luzes, jogos e extras (0.6)
- [ ] Luzes do teclado (`187C:0550`): descobrir quantas zonas o 5515 tem
- [ ] Regras por jogo, tecla G e energia do Windows junto com o modo
- [ ] Temperaturas sobre o jogo

### Etapa 7: publicação (1.0)
- [x] README com riscos e modelos testados
- [ ] Executável gerado pelo GitHub Actions, com SHA-256 e atestado de origem
- [ ] Consultar o nome no INPI
- [ ] Assinar o executável

## 8. O que aproveitar do nullware

**Nenhum código será copiado.** Só ideias, reescritas do zero:

| Ideia dele | No FanSentry |
|---|---|
| WMI direto em Rust | Igual, com lista fechada de operações e tempo limite |
| Não escrever velocidade de ventoinha | Mantido |
| Início automático só em `Program Files` | Mantido, incluindo funcionar na bateria |
| Lista fixa de perfis `0xA0` a `0xA5` | Trocada pelo que o firmware informa |
| Erros ignorados na bandeja | Mostrados e registrados |
| Sem testes | Simulador e testes desde o início |
| Scripts que desativam serviços da Dell | Não terá |

## 9. Código aberto

- **Licença sugerida:** MIT.
- Não copiar código do tcc-g15, que é GPL-3.0.
- Citar como referência: documentação do kernel Linux (`alienware-wmi`), tcc-g15, alien-tools e nullware.
- Não usar "Dell" nem "Alienware" no nome, só na descrição, sempre com "unofficial" ou "não oficial".

## 10. Para continuar

Abra um chat nesta pasta e envie:

> Leia o PLANO.md e faça somente a Etapa 1. Pare antes da Etapa 2.

Fazer uma etapa por chat ajuda a economizar o limite de uso.

## 11. Funções do AWCC no FanSentry

| Função do AWCC | No FanSentry | Etapa |
|---|---|---|
| Temperatura e rotação | Tela Início, com histórico | 1 a 3 |
| Perfis térmicos e G-Mode | Três modos em um clique: Balanced, G-Mode e Personalizado | 4 e 5 |
| Curva de ventoinha | Editor com mínimo seguro | 5 |
| Luzes (AlienFX) | Cor por zona e brilho | 6 |
| Biblioteca e perfis por jogo | Lista de regras: jogo e modo | 6 |
| Informações sobre o jogo (overlay) | Temperatura e rotação. FPS fica para avaliar depois | 6 |
| Energia | Troca opcional do modo de energia do Windows | 6 |
| Overclock | **Não terá:** risco alto e pouco ganho num notebook que já esquenta | – |
| Macros e periféricos Alienware | **Não terá:** dependem de aparelhos que você não usa aqui | – |
| Aviso de ventoinha travada | **Novo**, não achei equivalente no AWCC | 2 |

## 12. Telas

O protótipo é a referência visual. Os dados dele são de exemplo. Logo, cores, letra e movimento estão em `docs/marca/IDENTIDADE.md`.

| Programa | O que aproveitamos |
|---|---|
| G-Helper (ASUS) | Modos em um clique, tudo à mão, troca automática |
| FanControl | Editor de curva direto no gráfico, com ajuste fino |
| Lenovo Legion Toolkit | Regras automáticas e nenhum serviço pesado |
| AWCC | O que evitar: peso, telas demais e função escondida |

- **A primeira tela responde uma pergunta:** a refrigeração está bem?
- **Problema tem ação:** o aviso de travamento diz o que fazer e traz o botão.
- **Uma cor de destaque (dourado) para o dado atual e outra (vermelho) só para problema.** Sem neon, degradê ou enfeite.
- **Ícones** de traço fino, desenhados para o projeto, sempre com texto ao lado.
- **Animações com função:** a ventoinha gira conforme a rotação, os números correm até o valor novo. Transições de até 0,3 s; números, 0,6 s.
- **Teclado e leitor de tela** funcionam em todos os controles.
- **Idiomas:** português e inglês, já que o projeto será aberto.

## Referências

- https://github.com/seerge/g-helper
- https://github.com/Rem0o/FanControl.Releases
- https://github.com/BartoszCichecki/LenovoLegionToolkit
- https://www.dell.com/support/manuals/en-us/alienware-command-center/awcc_ug_6.x/introduction (página bloqueada para leitura automática; usei só o resumo da busca)
- https://docs.kernel.org/wmi/devices/alienware-wmi.html
- https://github.com/T-Troll/alien-tools/issues/485
- https://github.com/AlexIII/tcc-g15
- https://github.com/Raiden1718x/nullware
