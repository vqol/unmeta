.class public Lh/`a b`/H;
.super Ljava/lang/Object;


# static fields
.field public static greylist-max-o a:I = 0x5

.field static whitelist en:Ljava/lang/Object; = .enum Lh/K;->A:Lh/K;

.field static whitelist fi:Ljava/lang/reflect/Field; = Lh/K;->A:Lh/K;

.field static whitelist final:I = 0x0

.field static whitelist me:Ljava/lang/reflect/Method; = Lh/K;->a()V

.field static whitelist mh:Ljava/lang/invoke/MethodHandle; = invoke-static@Lh/H;->foo()V

.field static whitelist mt:Ljava/lang/invoke/MethodType; = (I)V

.field static whitelist sa:Ljava/lang/Object; = .subannotation Lh/K;
    a = 0x1
.end subannotation

.field static whitelist `sp ace`:I = 0x0

.field static whitelist ty:Ljava/lang/Class; = Lh/K;


# instance fields
.field private blacklist b:Ljava/lang/invoke/MethodHandle;


# direct methods
.method public static greylist core-platform-api test-api foo()V
    .locals 3

    const-method-handle v0, instance-get@Lh/H;->b:I

    const-method-handle v0, static-put@Lh/H;->b:I

    const-method-type v1, (IJ)Lh/H;

    goto/32 :goto_0

    .line 70000
    .prologue
    .local v0, null:I
    .local v1, "x\n":I, "sig"
    .restart local v0    # null:I
    .end local v0    # null:I
    :goto_0
    nop

    .epilogue
    .source "foo \ud800 \u0000 \'"
    .line 5
    return-void
.end method


# virtual methods
.method public abstract blacklist ab(IJLjava/lang/String;)V
    .param p2    # J
        .annotation system Lh/K;
        .end annotation
    .end param
.end method
