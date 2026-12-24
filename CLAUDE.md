# FanSentry

Monitor leve de temperatura e ventoinhas para o Dell G15 5515, em Rust. O plano completo está em `PLANO.md`: leia antes de começar.

## Como trabalhar

- Responder em português do Brasil, em linguagem simples.
- Fazer **uma etapa do plano por chat** e parar no fim dela. O limite de uso é curto: evitar pesquisas e leituras desnecessárias.
- Marcar as caixas do `PLANO.md` conforme as tarefas forem concluídas e verificadas.

## Segurança do hardware

As ventoinhas deste notebook já travaram e causaram desligamentos por calor. Por isso:

- Até a Etapa 3, **somente leitura**. Usar apenas os pares método + operação listados na seção 5 do plano.
- Nunca chamar `Thermal_Control` nem `GameShiftStatus` com a operação `0x01` sem aprovação explícita do usuário na Etapa 4. A curva de ventoinha (Etapa 5) exige outra aprovação.
- `Thermal_Control` e `GameShiftStatus` `0x01` também não podem ser chamados por PowerShell ou scripts de teste.
- Não desativar nem encerrar o AWCC ou serviços da Dell.
- Não instalar driver próprio nem desligar proteções do Windows.

## Código

- Não copiar código do nullware, do tcc-g15 (GPL-3.0) nem do alien-tools.
- Testar primeiro no simulador, depois no notebook.
- Dependências novas só quando necessárias.
- As telas seguem `docs/prototipo/index.html` e a seção 12 do plano.
