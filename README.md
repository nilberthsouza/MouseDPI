# MouseDPI

Aplicativo de bandeja para Windows, escrito em Rust, que mostra e ajusta o DPI efetivo de um mouse Logitech sem fio.

![Menu do MouseDPI na bandeja do Windows](docs/menu.png)

## Recursos

- O ícone na bandeja mostra o DPI atual.
- Menu com valores de 200 a 2000 DPI.
- A escolha fica salva e é reaplicada quando o mouse é desligado e ligado de novo.
- Opção "Iniciar com o Windows".
- Ícone cinza quando o mouse está dormindo ou desligado.

## Como o DPI funciona aqui

O mouse usado no desenvolvimento (receptor `046D:C534`, WPID `4054`, provavelmente um M185 ou M170) não permite trocar o DPI do sensor. Ele permite mudar a escala do movimento dentro do próprio mouse (recurso HID++ `0x2205`), e é isso que o app ajusta.

O número mostrado é o **DPI efetivo**: a escala aplicada sobre 1000 DPI, o padrão de fábrica considerado para esse modelo (o valor está fixo no código, em `SENSOR_DPI`). Acima de 1000 o cursor anda mais, mas o sensor não fica mais preciso.

## Compatibilidade

Testado apenas com o mouse acima. Outros mouses Logitech ligados a um receptor e que tenham o recurso `0x2205` podem funcionar, mas o número de DPI só estará certo se o sensor for de 1000 DPI.

## Compilar

Requer Rust com a toolchain MSVC.

```powershell
cargo build --release
```

O executável é gerado em `target\release\mousedpi.exe`. Copie-o para uma pasta definitiva antes de marcar "Iniciar com o Windows", porque o início automático aponta para o local atual do arquivo.

## Testes

```powershell
cargo test
```

O teste que altera o mouse de verdade (e restaura o valor original) é opcional:

```powershell
cargo test -- --include-ignored
```

## Desinstalar

Desmarque "Iniciar com o Windows", clique em "Sair" e apague o executável. A escolha de DPI fica em `%APPDATA%\MouseDPI`.
