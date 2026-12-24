# Segurança do FanSentry

O Windows só libera a leitura das ventoinhas para administrador. Então o risco principal não é a internet (o programa não usa rede): é outro programa do computador usar o FanSentry para ganhar poder de administrador.

## Proteções

| Risco | Proteção |
|---|---|
| Mandar comando para as ventoinhas por engano | O código só conhece 8 leituras. Os comandos de controle não existem nele |
| Trocar o `.exe` por outro | Instalar em `Arquivos de Programas` (`instalar.ps1`). Enquanto roda, o arquivo fica bloqueado contra troca |
| Biblioteca falsa ao lado do programa | Só carrega bibliotecas da `System32` |
| Atalho que desvia a gravação do histórico | Junções e links são recusados, e a pasta fica presa enquanto o arquivo está aberto |
| Histórico adulterado ou gigante | Lê só os últimos 128 KB e ignora linhas inválidas. O arquivo é limitado a 2 MB, mais um anterior |
| Abrir a pasta do histórico como administrador | Abre pelo Explorador do Windows, com caminho completo |
| Ganchos de outros programas | Pontos de extensão antigos do Windows desligados no processo |
| Falha de memória | Rust, com CFG, CET, ASLR e DEP. `unsafe` só nas chamadas ao Windows |
| Interface da Dell travada | Limite de 5 s por chamada; as novas tentativas ficam cada vez mais espaçadas |
| Monitor parado com números velhos na tela | Um vigia troca os números por "Sem leitura" em cerca de 1 minuto |

## Limites conhecidos

- O executável não tem assinatura digital: o Windows mostra "Editor desconhecido".
- A janela também roda como administrador. O ideal é só o leitor ter esse poder.
- Um programa malicioso que já seja administrador pode tudo, inclusive enganar o FanSentry.
- Se o firmware informar números falsos, mas possíveis, o FanSentry não tem como saber.
- O aviso é só um aviso. O notebook continua dependendo da proteção de calor da própria Dell.

## Publicação

- [x] Rodar `cargo audit` a cada mudança, no GitHub Actions
- [x] Compilar com `--locked` nos servidores do GitHub e publicar o SHA-256 e o atestado de origem
- [ ] Assinar o executável
- [ ] Separar o leitor (administrador) da janela (usuário comum)

## Fontes

- [Segurança de bibliotecas, Microsoft](https://learn.microsoft.com/windows/win32/dlls/dynamic-link-library-security)
- [Como a Microsoft avalia bibliotecas plantadas](https://www.microsoft.com/en-us/msrc/blog/2018/04/triaging-a-dll-planting-vulnerability)
- [RedirectionGuard, Microsoft](https://www.microsoft.com/en-us/msrc/blog/2025/06/redirectionguard-mitigating-unsafe-junction-traversal-in-windows)
- [Ataques com atalhos, Zero Day Initiative](https://www.zerodayinitiative.com/blog/2024/7/29/breaking-barriers-and-assumptions-techniques-for-privilege-escalation-on-windows-part-1)
- [Falhas do AWCC corrigidas em 2026, Dell](https://dell.com/support/kbdoc/en-us/000501384/dsa-2026-334-security-update-for-dell-alienware-command-center-6-x-for-multiple-vulnerabilities)
