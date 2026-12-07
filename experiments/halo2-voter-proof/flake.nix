{
  description = "Tools to build and measure the Halo2 prototype of the proof that a sealed vote opens";

  # The nixpkgs revision of cardano-verifiable-encryption, so the Rust
  # toolchain is the one the ballot's encryption is built with.
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/7f4e8517083e42a1b38907598dadc02c7235b30e";

  outputs =
    { self, nixpkgs }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
    in
    {
      devShells.${system}.default = pkgs.mkShell {
        packages = [
          pkgs.cargo
          pkgs.rustc
          pkgs.time
          pkgs.util-linux
        ];
      };
    };
}
