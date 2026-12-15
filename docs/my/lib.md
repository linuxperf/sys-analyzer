## clap

- 对于由 `clap::Parser` 解析的配置结构体，所有接收选项值的字段都必须通过 `#[arg(value_parser = ...)]` 指定校验规则，在解析时拒绝非法值。
